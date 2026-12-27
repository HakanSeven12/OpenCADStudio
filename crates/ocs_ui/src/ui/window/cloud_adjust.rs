//! The Adjust Point Clouds pallet (POINTCLOUDADJUST): adjusts all placed
//! clouds of the drawing together, cloud to cloud. It floats beside the
//! drawing, which stays usable. No cloud moves until Accept; only linking
//! clouds into groups writes to the drawing before, each as an undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use document::Handle;
use iced::widget::{column, container, text, text_input};
use iced::{Color, Element, Fill, Theme};

use super::cloud_align::{answer_box, gap, green, label, line, number, orange, small, swatch, Look, FIXED_COLOR, MOVING_COLOR, TEXT};
use crate::entities::point_cloud_adjust::{CloudGroup, CloudTarget};
use crate::modules::civil::cloud_adjust::group::{is_whole, Frame, Linked};
use crate::modules::civil::cloud_adjust::run::{Answer, Kept, Outcome};
use crate::modules::civil::cloud_adjust::settings::{Setting, Settings, NOT_USED, OWN};
use crate::modules::civil::cloud_adjust::{Care, Role};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_align::settings::SETTINGS;
use crate::modules::civil::cloud_align::SliceKind;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};

#[path = "cloud_adjust_words.rs"]
pub mod words;

pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/cloud_adjust.svg");

/// The pallet. The settings stay for the next drawing.
#[derive(Debug, Default)]
pub struct CloudAdjust {
    pub show: bool,
    pub settings: Settings,
    /// The setting typed last, as typed.
    pub typing: Option<(Setting, String)>,
    pub settings_open: bool,
    pub work: Option<Work>,
}

impl CloudAdjust {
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

/// What a set of clouds was like, to see whether they changed.
pub type Marks = Vec<(Handle, String)>;

/// The clouds being adjusted in one drawing.
#[derive(Debug)]
pub struct Work {
    pub tab: u64,
    /// Tells the drawing from another one opened in the same tab.
    pub generation: u64,
    /// The length of a drawing unit.
    pub metres: f64,
    /// What each cloud does. A cloud that is not in here is left out.
    pub roles: BTreeMap<Handle, Role>,
    /// The targets with their clouds, in the coordinates of the files: they go
    /// with a cloud that moves.
    pub targets: Vec<(Handle, CloudTarget)>,
    pub level_held: bool,
    pub look_elsewhere: bool,
    /// Pairs the user left out, the smaller handle first.
    pub left_out: BTreeSet<(Handle, Handle)>,
    /// The clouds ticked for a new group, while one is made.
    pub linking: Option<BTreeSet<Handle>>,
    pub running: Option<Running>,
    /// What the clouds were like when it started: an answer is only good for
    /// clouds that are still like that.
    pub marks: Marks,
    /// The clouds made ready and the pairs fitted, kept while the window is
    /// open.
    pub kept: Kept,
    pub answer: Option<Answer>,
    /// What does not agree, or is not certain, was checked by eye.
    pub checked: bool,
    /// What the clouds were like after Accept.
    pub accepted: Option<Marks>,
    /// What there is to say beside the answer.
    pub said: Option<String>,
    /// The pair the right view cuts through, as a place in the answer.
    pub pair: Option<usize>,
    /// The right view shows it after the adjustment.
    pub after: bool,
    pub slice: SliceKind,
    /// The slice as typed, in drawing units and degrees.
    pub slice_at: String,
    pub slice_thick: String,
    pub slice_bearing: String,
}

impl Work {
    pub fn new(tab: u64, generation: u64, metres: f64) -> Self {
        Self {
            tab,
            generation,
            metres,
            roles: BTreeMap::new(),
            targets: Vec::new(),
            level_held: true,
            look_elsewhere: true,
            left_out: BTreeSet::new(),
            linking: None,
            running: None,
            marks: Vec::new(),
            kept: Kept::default(),
            answer: None,
            checked: false,
            accepted: None,
            said: None,
            pair: None,
            after: true,
            slice: SliceKind::Plan,
            slice_at: String::new(),
            slice_thick: String::new(),
            slice_bearing: String::new(),
        }
    }

    pub fn role(&self, handle: Handle) -> Role {
        self.roles.get(&handle).copied().unwrap_or(Role::LeftOut)
    }

    pub fn takes(&self, handle: Handle) -> bool {
        self.role(handle) != Role::LeftOut
    }

    pub fn outcome(&self) -> Option<&Outcome> {
        match self.answer.as_ref()? {
            Answer::Adjusted(outcome) => Some(outcome),
            _ => None,
        }
    }

    /// The adjustment Accept would take: one that is not in the drawing yet,
    /// with what is not certain in it checked.
    pub fn acceptable(&self) -> Option<&Outcome> {
        let good = |o: &&Outcome| o.care() <= Care::Good || self.checked;
        self.outcome().filter(|_| self.running.is_none() && self.accepted.is_none() && !self.ticks_changed()).filter(good)
    }

    /// Other pairs are ticked than those the answer was made with.
    pub fn ticks_changed(&self) -> bool {
        self.outcome().is_some_and(|o| o.job.left_out != self.left_out)
    }

    /// Why no run can start.
    pub fn missing(&self) -> Option<String> {
        let any = |role: Role| self.roles.values().any(|r| *r == role);
        if !any(Role::Moves) {
            return Some(crate::tr!("cloud-adjust", "nothing-moves"));
        }
        let pulled = self.targets.iter().any(|(cloud, t)| t.used && self.takes(*cloud));
        (!any(Role::Fixed) && !pulled).then(|| crate::tr!("cloud-adjust", "nothing-fixed"))
    }

    /// Something the answer hangs on was changed: it is no longer true, and a
    /// run under way is for nothing.
    pub fn forget_answer(&mut self, why: Option<String>) {
        self.stop();
        self.answer = None;
        self.checked = false;
        self.accepted = None;
        self.pair = None;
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
pub enum CloudAdjustMsg {
    Role(Handle, Role),
    LinkOpen,
    LinkTick(Handle),
    Link,
    TakeOut(Handle),
    BringAlong(Handle),
    AddTarget(Handle),
    TargetUsed(usize),
    RemoveTarget(usize),
    Level(bool),
    LookElsewhere,
    SettingsOpen,
    Setting(Setting, String),
    Adjust,
    Cancel,
    /// The run of this number ended.
    Finished(u64),
    /// Show a pair in the right view.
    Pair(usize),
    /// Use a pair, or leave it out of the next run.
    UsePair(usize),
    Checked,
    After(bool),
    Slice(SliceKind),
    SliceAt(String),
    SliceThick(String),
    SliceBearing(String),
    Accept,
    SaveReport,
    /// The file chosen for the report.
    ReportFile(Option<std::path::PathBuf>),
    Close,
}

fn msg(m: CloudAdjustMsg) -> Message {
    Message::CloudAdjust(m)
}

/// A cloud as the pallet lists it.
#[derive(Clone, Debug)]
pub struct Listed {
    pub handle: Handle,
    pub name: String,
    pub frame: Frame,
    pub group: Option<CloudGroup>,
}

/// The point clouds of a drawing, as the pallet lists them.
pub fn listed(document: &document::Document) -> Vec<Listed> {
    let one = |cloud: super::cloud_align::Listed| {
        let document::EntityType::Extended(extended) = document.get_entity(cloud.handle)? else { return None };
        let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data else { return None };
        let v = |v: document::types::Vector3| glam::DVec3::new(v.x, v.y, v.z);
        let axes = [data.ucs_x_direction, data.ucs_y_direction, data.ucs_z_direction].map(v);
        let group = CloudGroup::of(&extended.common);
        Some(Listed { handle: cloud.handle, name: cloud.name, frame: Frame { origin: v(data.ucs_origin), axes }, group })
    };
    super::cloud_align::listed(document).into_iter().filter_map(one).collect()
}

/// The groups among some clouds, by name, each with its clouds.
pub fn groups(clouds: &[Listed]) -> BTreeMap<&str, Vec<&Listed>> {
    let mut out: BTreeMap<&str, Vec<&Listed>> = BTreeMap::new();
    for cloud in clouds {
        if let Some(group) = &cloud.group {
            out.entry(&group.name).or_default().push(cloud);
        }
    }
    out
}

fn whole(group: &[&Listed]) -> bool {
    let linked = |c: &&Listed| c.group.as_ref().map(|g| Linked { linked: Frame::from_numbers(&g.place), now: c.frame });
    is_whole(&group.iter().filter_map(linked).collect::<Vec<_>>())
}

/// The most the answer takes of the height of the pallet.
const ANSWER_HEIGHT: f32 = 430.0;

fn field<'a>(value: &str, width: f32, on: impl Fn(String) -> CloudAdjustMsg + 'a) -> Element<'a, Message> {
    text_input("", value).on_input(move |v| msg(on(v))).padding([2, 6]).size(TEXT).width(width).into()
}

fn button<'a>(name: String, m: CloudAdjustMsg, on: bool) -> Element<'a, Message> {
    kit::text_button(name, Some(msg(m)), on)
}

/// The colour something is shown in, in the pallet.
fn color(care: Care) -> fn(&Theme) -> Color {
    match care {
        Care::Quiet => chrome::muted,
        Care::Good => green,
        Care::Look => chrome::warning,
        Care::Bad => orange,
    }
}

fn sign(care: Care) -> &'static str {
    match care {
        Care::Quiet => "–",
        Care::Good => "✓",
        Care::Look => "→",
        Care::Bad => "!",
    }
}

fn signed<'a>(care: Care) -> Element<'a, Message> {
    let color = color(care);
    let sign = text(sign(care)).size(TEXT).style(move |theme: &Theme| text::Style { color: Some(color(theme)) });
    container(sign).width(12).into()
}

fn clouds_view<'a>(work: &Work, clouds: &[Listed]) -> Element<'a, Message> {
    let mut list = column![small(crate::tr!("cloud-adjust", "roles-hint"))].spacing(3);
    for cloud in clouds {
        let role = work.role(cloud.handle);
        let choice = |name: String, to: Role| button(name, CloudAdjustMsg::Role(cloud.handle, to), role == to);
        list = list.push(label(cloud.name.clone())).push(line(vec![
            choice(crate::tr!("cloud-adjust", "fixed"), Role::Fixed),
            choice(crate::tr!("cloud-adjust", "moves"), Role::Moves),
            choice(crate::tr!("cloud-adjust", "left-out"), Role::LeftOut),
            gap(),
            kit::text_button(crate::tr!("cloud-adjust", "add-target"), work.takes(cloud.handle).then(|| msg(CloudAdjustMsg::AddTarget(cloud.handle))), false),
        ]));
    }
    list.into()
}

fn groups_view<'a>(work: &Work, clouds: &[Listed]) -> Element<'a, Message> {
    let mut list = column![].spacing(3);
    let groups = groups(clouds);
    if groups.is_empty() {
        list = list.push(small(crate::tr!("cloud-adjust", "no-groups")));
    }
    for (name, members) in &groups {
        let whole = whole(members);
        list = list.push(label(name.to_string()));
        for cloud in members {
            let mut items = vec![small(cloud.name.clone()), gap()];
            if !whole {
                items.push(button(crate::tr!("cloud-adjust", "bring-along"), CloudAdjustMsg::BringAlong(cloud.handle), false));
            }
            items.push(button(crate::tr!("cloud-adjust", "take-out"), CloudAdjustMsg::TakeOut(cloud.handle), false));
            list = list.push(line(items));
        }
        if !whole {
            list = list.push(kit::form::hint(crate::tr!("cloud-adjust", "not-whole"), true));
        }
    }
    let free: Vec<&Listed> = clouds.iter().filter(|c| c.group.is_none()).collect();
    if free.len() >= 2 {
        list = list.push(line(vec![button(crate::tr!("cloud-adjust", "new-group"), CloudAdjustMsg::LinkOpen, work.linking.is_some())]));
    }
    if let Some(ticked) = &work.linking {
        list = list.push(small(crate::tr!("cloud-adjust", "link-hint")));
        for cloud in free {
            list = list.push(kit::form::check(cloud.name.clone(), ticked.contains(&cloud.handle), Some(msg(CloudAdjustMsg::LinkTick(cloud.handle)))));
        }
        list = list.push(line(vec![kit::text_button(crate::tr!("cloud-adjust", "link"), (ticked.len() >= 2).then(|| msg(CloudAdjustMsg::Link)), true)]));
    }
    list.into()
}

fn targets_view<'a>(work: &Work, clouds: &[Listed]) -> Element<'a, Message> {
    if work.targets.is_empty() {
        return small(crate::tr!("cloud-adjust", "no-targets"));
    }
    let mut list = column![].spacing(3);
    for (k, (on, target)) in work.targets.iter().enumerate() {
        let cloud = clouds.iter().find(|c| c.handle == *on).map_or_else(String::new, |c| c.name.clone());
        let [east, north, height] = target.known;
        list = list
            .push(line(vec![
                label(crate::tr!("cloud-adjust", "target-row", name = target.name.clone(), cloud = cloud)),
                gap(),
                kit::form::check(crate::tr!("cloud-adjust", "target-used"), target.used, Some(msg(CloudAdjustMsg::TargetUsed(k)))),
                button(crate::tr!("cloud-align", "remove"), CloudAdjustMsg::RemoveTarget(k), false),
            ]))
            .push(small(format!("{east:.4}, {north:.4}, {height:.4}")));
    }
    list.push(small(crate::tr!("cloud-adjust", "target-check"))).into()
}

fn level_view<'a>(work: &Work) -> Element<'a, Message> {
    column![
        line(vec![
            button(crate::tr!("cloud-align", "hold-level"), CloudAdjustMsg::Level(true), work.level_held),
            button(crate::tr!("cloud-align", "free-level"), CloudAdjustMsg::Level(false), !work.level_held),
        ]),
        kit::form::check(crate::tr!("cloud-adjust", "look-elsewhere"), work.look_elsewhere, Some(msg(CloudAdjustMsg::LookElsewhere))),
        small(crate::tr!("cloud-adjust", "look-elsewhere-why")),
    ]
    .spacing(3)
    .into()
}

fn settings_view<'a>(pallet: &CloudAdjust) -> Element<'a, Message> {
    let mut list = column![kit::category_bar(crate::t!("Settings").into_owned(), !pallet.settings_open, msg(CloudAdjustMsg::SettingsOpen))].spacing(3);
    if pallet.settings_open {
        let own = OWN.iter().map(|(setting, unit, _)| (Setting::Own(*setting), *unit));
        let fit = SETTINGS.iter().filter(|(s, _, _)| !NOT_USED.contains(s)).map(|(setting, unit, _)| (Setting::Fit(*setting), *unit));
        for (setting, unit) in own.chain(fit) {
            let typed = pallet.typing.as_ref().filter(|(typing, _)| *typing == setting).map(|(_, typed)| typed.clone());
            let bad = typed.is_some() && pallet.mistyped();
            let value = typed.unwrap_or_else(|| pallet.settings.get(setting).to_string());
            let name = container(label(words::setting_text(setting))).width(Fill);
            let unit = container(small(if bad { "!".to_string() } else { unit.symbol().to_string() })).width(34);
            list = list.push(line(vec![name.into(), field(&value, 80.0, move |v| CloudAdjustMsg::Setting(setting, v)), unit.into()]));
        }
    }
    list.into()
}

fn slice_view<'a>(work: &Work) -> Element<'a, Message> {
    let kind = |name: String, kind: SliceKind| button(name, CloudAdjustMsg::Slice(kind), work.slice == kind);
    let at = if work.slice == SliceKind::Plan { crate::tr!("cloud-align", "slice-height") } else { crate::tr!("cloud-align", "slice-offset") };
    let mut list = column![].spacing(3);
    if let Some((outcome, pair)) = work.outcome().zip(work.pair) {
        let pair = &outcome.adjusted.pairs[pair];
        list = list.push(line(vec![swatch(FIXED_COLOR), label(outcome.name(pair.a)), swatch(MOVING_COLOR), label(outcome.name(pair.b))]));
        if work.accepted.is_none() {
            list = list.push(line(vec![
                button(crate::tr!("cloud-adjust", "before"), CloudAdjustMsg::After(false), !work.after),
                button(crate::tr!("cloud-adjust", "after"), CloudAdjustMsg::After(true), work.after),
            ]));
        }
    }
    list = list
        .push(line(vec![
            kind(crate::tr!("cloud-align", "slice-plan"), SliceKind::Plan),
            kind(crate::tr!("cloud-align", "slice-along"), SliceKind::Along),
            kind(crate::tr!("cloud-align", "slice-across"), SliceKind::Across),
        ]))
        .push(line(vec![
            label(at),
            field(&work.slice_at, 80.0, CloudAdjustMsg::SliceAt),
            label(crate::tr!("cloud-align", "slice-thick")),
            field(&work.slice_thick, 60.0, CloudAdjustMsg::SliceThick),
        ]));
    if work.slice != SliceKind::Plan {
        list = list.push(line(vec![label(crate::tr!("cloud-align", "slice-bearing")), field(&work.slice_bearing, 80.0, CloudAdjustMsg::SliceBearing)]));
    }
    list.into()
}

/// A row of the answer: its sign, and its lines beside it.
fn item<'a>(care: Care, head: Element<'a, Message>, lines: Vec<String>) -> Element<'a, Message> {
    let body = column![head].extend(lines.into_iter().map(small)).spacing(1).width(Fill);
    iced::widget::row![signed(care), body].spacing(4).into()
}

fn outcome_view<'a>(work: &Work, o: &Outcome) -> Element<'a, Message> {
    let a = &o.adjusted;
    let care = o.care();
    let mut head = vec![label(crate::tr!("cloud-adjust", "counts", pairs = a.pairs.len() as i64, loops = a.loops.len() as i64))];
    head.extend(words::remarks(o).into_iter().map(label));
    if care > Care::Good && work.accepted.is_none() {
        head.push(small(crate::tr!("cloud-adjust", "nothing-left-out")));
        head.push(kit::form::check(crate::tr!("cloud-adjust", "checked"), work.checked, Some(msg(CloudAdjustMsg::Checked))));
    }
    let mut list = column![answer_box(Look { color: color(care), sign: sign(care), heading: words::heading_text(care) }, head)].spacing(5);

    list = list.push(label(crate::tr!("cloud-adjust", "clouds-head")));
    for station in 0..a.stations.len() {
        list = list.push(item(o.station_care(station), label(o.name(station)), words::cloud_lines(o, station)));
    }
    list = list.push(label(crate::tr!("cloud-adjust", "pairs-head")));
    // what wants looking at comes first
    let mut order: Vec<usize> = (0..a.pairs.len()).collect();
    order.sort_by_key(|p| std::cmp::Reverse(o.pair_care(&a.pairs[*p])));
    for p in order {
        let pair = &a.pairs[p];
        let (x, y) = (o.job.members[pair.a].handle, o.job.members[pair.b].handle);
        let used = !work.left_out.contains(&(x.min(y), x.max(y)));
        let name = button(words::pair_name(o, pair), CloudAdjustMsg::Pair(p), work.pair == Some(p));
        let tick = kit::form::check_box(used, Some(msg(CloudAdjustMsg::UsePair(p))));
        list = list.push(item(o.pair_care(pair), line(vec![tick, name]), words::pair_lines(o, pair)));
    }
    if !a.loops.is_empty() {
        list = list.push(label(crate::tr!("cloud-adjust", "loops-head")));
        for (k, l) in a.loops.iter().enumerate() {
            list = list.push(item(if l.disagrees { Care::Bad } else { Care::Good }, small(words::loop_line(o, k)), Vec::new()));
        }
    }
    if !a.marks.is_empty() {
        list = list.push(label(crate::tr!("cloud-adjust", "targets-head")));
        for (k, m) in a.marks.iter().enumerate() {
            list = list.push(item(if m.disagrees { Care::Bad } else { Care::Good }, small(words::target_line(o, k)), Vec::new()));
        }
    }
    list.into()
}

fn run_view<'a>(pallet: &CloudAdjust, work: &Work) -> Element<'a, Message> {
    if let Some(running) = &work.running {
        let percent = running.progress.percent.load(std::sync::atomic::Ordering::Relaxed);
        let bar = iced::widget::progress_bar(0.0..=100.0, f32::from(percent)).girth(8);
        return column![
            line(vec![
                label(format!("{percent} %  {}", words::stage_text(running.progress.stage()))),
                gap(),
                button(crate::t!("Cancel").into_owned(), CloudAdjustMsg::Cancel, false),
            ]),
            bar
        ]
        .spacing(4)
        .into();
    }
    let missing = work.missing();
    let settings = !pallet.mistyped() && pallet.settings.in_order();
    let ready = missing.is_none() && settings;
    let go = kit::text_button(crate::tr!("cloud-adjust", "adjust"), ready.then(|| msg(CloudAdjustMsg::Adjust)), ready && (work.answer.is_none() || work.ticks_changed()));
    let mut list = column![line(vec![go])].spacing(4);
    if let Some(missing) = missing {
        list = list.push(kit::form::hint(missing, false));
    }
    if !settings {
        list = list.push(kit::form::hint(crate::tr!("cloud-adjust", "check-settings"), true));
    }
    if work.ticks_changed() {
        list = list.push(kit::form::hint(crate::tr!("cloud-adjust", "again"), false));
    }
    if let Some(said) = &work.said {
        list = list.push(label(said.clone()));
    }
    let refused = |body: String| answer_box(Look { color: chrome::danger, sign: "×", heading: crate::tr!("cloud-adjust", "nothing") }, vec![label(body)]);
    match &work.answer {
        None => list,
        Some(Answer::Nothing(why)) => list.push(refused(words::nothing_text(*why))),
        Some(Answer::Refused(why)) => list.push(refused(super::cloud_align::words::refusal_text(why))),
        Some(Answer::Adjusted(outcome)) => list.push(outcome_view(work, outcome)),
    }
    .into()
}

/// The pallet over the drawing `tab`, whose point clouds are `clouds`.
pub fn view<'a>(pallet: &'a CloudAdjust, tab: u64, clouds: &[Listed], width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::CloudAdjust, crate::t!("Adjust Point Clouds").into_owned(), chrome);
    let Some(work) = &pallet.work else {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-adjust", "start-hint")), width);
    };
    if work.tab != tab {
        return kit::palette(title_bar, kit::empty_state(crate::tr!("cloud-adjust", "other-drawing")), width);
    }
    let part = |title: String, body: Element<'a, Message>| column![kit::form::section(title), container(body).padding([4, 8])];
    let body = column![
        part(crate::tr!("cloud-adjust", "step-clouds"), clouds_view(work, clouds)),
        part(crate::tr!("cloud-adjust", "step-groups"), groups_view(work, clouds)),
        part(crate::tr!("cloud-adjust", "step-targets"), targets_view(work, clouds)),
        part(crate::tr!("cloud-adjust", "step-level"), level_view(work)),
        container(settings_view(pallet)).padding([4, 8]),
        part(crate::tr!("cloud-adjust", "slice"), slice_view(work)),
    ]
    .spacing(km::TOOL_GAP);
    // Adjust and its answer stay in sight, whatever is scrolled above them
    let answer = kit::scroll_area_up_to(part(crate::tr!("cloud-adjust", "step-adjust"), run_view(pallet, work)), ANSWER_HEIGHT);
    let footer = kit::form::footer(vec![
        kit::text_button(crate::tr!("cloud-adjust", "accept"), work.acceptable().map(|_| msg(CloudAdjustMsg::Accept)), true),
        kit::text_button(crate::tr!("cloud-adjust", "save-report"), work.outcome().map(|_| msg(CloudAdjustMsg::SaveReport)), false),
        button(crate::t!("Close").into_owned(), CloudAdjustMsg::Close, false),
    ]);
    kit::palette(title_bar, column![container(kit::scroll_area(body)).height(Fill), answer, footer], width)
}
