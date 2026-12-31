//! The EDITCORRIDORPROPERTIES panel: a corridor's regions with their
//! stations and assembly, how often each applies it, its targets, and the
//! strips that carry on at the slope between two strings, and the lines it
//! follows that are gone with what could take their place. Apply writes them
//! all as one undo step.

use std::collections::HashMap;
use std::sync::Arc;

use document::classes::aec::civil::{CorridorDefinition, CorridorRegion, CurveStations, RegionFrequency, RegionTarget, TargetKind};
use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Element, Fill};

use crate::entities::corridor_crossfall::Crossfall;
use crate::entities::corridor_edit::TargetSlot;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};

/// An object of the drawing as a list offers it: its name and handle.
pub type Named = (String, u64);

/// A strip of a region that carries on at the slope between two strings,
/// as edited here: the region by its place in the panel's list, which
/// renaming does not change; Apply puts the regions in station order. A
/// string not picked yet is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub baseline: usize,
    pub region: usize,
    pub subassembly: u64,
    pub lines: [Option<u64>; 2],
}

/// A line the corridor follows that is gone, and the lines that could take
/// its place. Nothing is put in until the row is ticked and applied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoneRow {
    pub handle: u64,
    /// What it was known by, and where it was used, as told to the user.
    pub name: String,
    pub place: String,
    /// Whether it was used for levels: a line put in its place needs them.
    pub levels: bool,
    /// The lines that could take its place, each with how it is told.
    pub candidates: Vec<(u64, String)>,
    /// The one chosen: the only one that fits, or the one picked.
    pub chosen: Option<u64>,
    /// Whether the chosen one is put in its place.
    pub used: bool,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The id of the drawing tab the panel was opened on.
    pub tab: u64,
    pub corridors: Vec<Named>,
    pub corridor: Option<Named>,
    /// The definition as the drawing holds it, and as edited here.
    pub was: Option<Arc<CorridorDefinition>>,
    pub now: CorridorDefinition,
    /// Why the corridor is only shown.
    pub locked: Option<String>,
    pub assemblies: Vec<Named>,
    pub surfaces: Vec<Named>,
    /// The targets each assembly takes.
    pub slots: HashMap<u64, Vec<TargetSlot>>,
    /// The stations each baseline's alignment runs over.
    pub ranges: Vec<Option<(f64, f64)>>,
    /// The lines selected in the drawing, for width targets.
    pub lines: Vec<u64>,
    /// Those of them with elevations of their own, for level targets.
    pub levels: Vec<u64>,
    /// The crossfall rules as edited here, and as the drawing holds them.
    pub rules: Vec<Rule>,
    pub rules_was: Vec<Rule>,
    /// What each string is called: its name, its layer or its handle.
    pub string_names: HashMap<u64, String>,
    /// For each rule of the shown region, by its subassembly: the slope at
    /// the region's start as a check, or why there is none.
    pub start_slopes: HashMap<u64, String>,
    /// The string the panel stepped aside to pick: its subassembly and which
    /// of the two.
    pub picking: Option<(u64, usize)>,
    /// The lines it follows that are gone.
    pub gone: Vec<GoneRow>,
    /// The gone line the panel stepped aside to pick a line for.
    pub gone_picking: Option<u64>,
    /// The region shown: its baseline and its place there.
    pub region: (usize, usize),
    pub fields: Fields,
    pub error: Option<String>,
}

/// The shown region's typed fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub name: String,
    pub start: String,
    pub end: String,
    pub tangents: String,
    pub curves: String,
    pub spirals: String,
    pub profile_curves: String,
    pub mid_ordinate: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    Horizontal,
    Superelevation,
    Profile,
    HighLow,
    TargetCorners,
    TargetEnds,
}

#[derive(Debug, Clone)]
pub enum CorridorPropertiesMsg {
    Corridor(Named),
    Region(usize, usize),
    Name(String),
    Start(String),
    End(String),
    Assembly(Named),
    Tangents(String),
    Curves(String),
    Spirals(String),
    ProfileCurves(String),
    MidOrdinate(String),
    CurveStations(CurveStations),
    Tick(Tick, bool),
    /// Cut the region in two at its middle.
    Split,
    Remove,
    /// The surface of the target slot.
    Surface(usize, Named),
    /// The lines selected in the drawing become the target slot's.
    Lines(usize),
    /// Pick the first (0) or second (1) string the subassembly's top takes
    /// its slope from.
    CrossfallPick(u64, usize),
    /// The subassembly keeps its own slope again.
    CrossfallClear(u64),
    Farthest(usize, bool),
    Clear(usize),
    /// The line (second) chosen to take the place of a gone one (first).
    GoneChoose(u64, u64),
    /// The chosen line is put in the place of the gone one, or not.
    GoneUse(u64, bool),
    /// Zoom to a line offered.
    GoneZoom(u64),
    /// Pick in the drawing a line to take the place of the gone one.
    GonePick(u64),
    Apply,
}

/// Stations nearer than this are one.
const SAME: f64 = 1e-6;

fn shown(v: f64) -> String {
    let text = format!("{v:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn typed(text: &str, what: &str) -> Result<f64, String> {
    let found = text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    found.ok_or_else(|| crate::tf!("{} is not a number.", what).into_owned())
}

impl State {
    pub fn shown_region(&self) -> Option<&CorridorRegion> {
        self.now.baselines.get(self.region.0)?.regions.get(self.region.1)
    }

    fn shown_region_mut(&mut self) -> Option<&mut CorridorRegion> {
        self.now.baselines.get_mut(self.region.0)?.regions.get_mut(self.region.1)
    }

    /// The targets the shown region's assembly takes.
    pub fn shown_slots(&self) -> &[TargetSlot] {
        self.shown_region().and_then(|r| self.slots.get(&r.assembly)).map_or(&[], Vec::as_slice)
    }

    /// The selected lines a target of this kind can follow in the shown
    /// region: not the alignment its own baseline runs along.
    fn selected(&self, kind: TargetKind) -> Vec<u64> {
        let own = self.now.baselines.get(self.region.0).map(|b| b.alignment);
        let all = if kind == TargetKind::Elevation { &self.levels } else { &self.lines };
        all.iter().copied().filter(|h| Some(*h) != own).collect()
    }

    /// Fills the fields from the shown region.
    pub fn show(&mut self) {
        let Some(r) = self.shown_region() else {
            self.fields = Fields::default();
            return;
        };
        let f = &r.frequency;
        self.fields = Fields {
            name: r.name.clone(),
            start: shown(r.start),
            end: shown(r.end),
            tangents: shown(f.along_tangents),
            curves: shown(f.along_curves),
            spirals: shown(f.along_spirals),
            profile_curves: shown(f.along_profile_curves),
            mid_ordinate: shown(f.curve_mid_ordinate),
        };
    }

    /// Takes the fields into the shown region.
    fn take(&mut self) -> Result<(), String> {
        let Some(r) = self.shown_region() else { return Ok(()) };
        let mut r = r.clone();
        let name = self.fields.name.trim();
        if name.is_empty() {
            return Err(t!("A region needs a name.").into_owned());
        }
        r.name = name.to_string();
        let f = &self.fields;
        // A field left alone keeps the value it was filled from in full.
        let number = |text: &str, old: f64, what: &str| if text == shown(old) { Ok(old) } else { typed(text, what) };
        let step = |text: &str, old: f64, what: &str| {
            let v = number(text, old, what)?;
            if v > 0.0 { Ok(v) } else { Err(crate::tf!("{} must be more than zero.", what).into_owned()) }
        };
        r.start = number(&f.start, r.start, &t!("Start station"))?;
        r.end = number(&f.end, r.end, &t!("End station"))?;
        let q = &mut r.frequency;
        q.along_tangents = step(&f.tangents, q.along_tangents, &t!("Along tangents"))?;
        q.along_curves = step(&f.curves, q.along_curves, &t!("Along curves"))?;
        q.along_spirals = step(&f.spirals, q.along_spirals, &t!("Along spirals"))?;
        q.along_profile_curves = step(&f.profile_curves, q.along_profile_curves, &t!("Along vertical curves"))?;
        q.curve_mid_ordinate = step(&f.mid_ordinate, q.curve_mid_ordinate, &t!("Mid-ordinate"))?;
        if let Some(own) = self.shown_region_mut() {
            *own = r;
        }
        Ok(())
    }

    /// The definition to write, or what is wrong with it.
    pub fn request(&self) -> Result<CorridorDefinition, String> {
        let mut state = self.clone();
        state.take()?;
        let mut now = state.now;
        for (b, line) in now.baselines.iter_mut().enumerate() {
            if line.regions.is_empty() {
                return Err(crate::tf!("Baseline {} needs a region.", line.name).into_owned());
            }
            for r in &line.regions {
                if r.start >= r.end - SAME {
                    return Err(crate::tf!("Region {} must end after it starts.", r.name).into_owned());
                }
                let range = self.ranges.get(b).copied().flatten();
                if let Some((from, to)) = range.filter(|(from, to)| r.start < from - 1e-3 || r.end > to + 1e-3) {
                    return Err(crate::tf!("Region {} must stay between stations {} and {} of the alignment.", r.name, shown(from), shown(to)).into_owned());
                }
            }
            line.regions.sort_by(|a, b| a.start.total_cmp(&b.start));
            if let Some(w) = line.regions.windows(2).find(|w| w[1].start < w[0].end - SAME) {
                return Err(crate::tf!("Regions {} and {} overlap.", w[0].name, w[1].name).into_owned());
            }
            for (i, r) in line.regions.iter().enumerate() {
                if line.regions[..i].iter().any(|o| o.name == r.name) {
                    return Err(crate::tf!("Two regions are named {}.", r.name).into_owned());
                }
            }
        }
        Ok(crate::entities::corridor_gone::swap(&now, &[], &self.swaps()).0)
    }

    /// The crossfall rules to write with the definition `now` that
    /// [`Self::request`] gives, or what is wrong with them.
    pub fn request_rules(&self, now: &CorridorDefinition) -> Result<Vec<Crossfall>, String> {
        let mut out = Vec::new();
        let swaps = self.swaps();
        for rule in &self.rules {
            let part = self.part_name(rule.subassembly);
            let [Some(first), Some(second)] = rule.lines.map(|l| l.map(|l| swaps.iter().find(|s| s.0 == l).map_or(l, |s| s.1))) else {
                return Err(crate::tf!("Pick both strings {} takes its crossfall from, or clear them.", part).into_owned());
            };
            if first == second {
                return Err(crate::tf!("The two strings {} takes its crossfall from must be two.", part).into_owned());
            }
            let Some(region) = self.placed(rule.baseline, rule.region).filter(|r| now.baselines.get(rule.baseline).is_some_and(|b| *r < b.regions.len())) else { continue };
            out.push(Crossfall { baseline: rule.baseline, region, subassembly: rule.subassembly, lines: [first, second] });
        }
        Ok(out)
    }

    /// Where the region at `place` of baseline `b` in the panel's list comes
    /// once [`Self::request`] has put the regions in station order.
    pub fn placed(&self, b: usize, place: usize) -> Option<usize> {
        let mut state = self.clone();
        state.take().ok()?;
        let regions = &state.now.baselines.get(b)?.regions;
        let mut order: Vec<usize> = (0..regions.len()).collect();
        order.sort_by(|x, y| regions[*x].start.total_cmp(&regions[*y].start));
        order.iter().position(|o| *o == place)
    }

    /// The ticked rows: each gone line with the one put in its place.
    pub fn swaps(&self) -> Vec<(u64, u64)> {
        self.gone.iter().filter(|r| r.used).filter_map(|r| Some((r.handle, r.chosen?))).collect()
    }

    /// Takes the line `line`, told as `told`, as the one chosen to take the
    /// place of the gone line `gone`.
    pub fn choose_picked(&mut self, gone: u64, line: u64, told: String) {
        let Some(row) = self.gone.iter_mut().find(|r| r.handle == gone) else { return };
        if !row.candidates.iter().any(|c| c.0 == line) {
            row.candidates.push((line, told));
        }
        self.update(CorridorPropertiesMsg::GoneChoose(gone, line));
    }

    /// Whether Apply has something to write.
    pub fn changed(&self) -> bool {
        self.request().is_ok_and(|now| self.request_rules(&now).is_ok() && (self.was.as_ref().is_some_and(|was| **was != now) || self.rules != self.rules_was || !self.swaps().is_empty()))
    }

    /// The name of the subassembly `h` as the target slots give it.
    fn part_name(&self, h: u64) -> String {
        self.slots.values().flatten().find(|s| s.subassembly == h).map_or_else(|| format!("{h:X}"), |s| s.part.clone())
    }

    /// The parts of the shown region's assembly that are strips: those
    /// that take a width target.
    pub fn strips(&self) -> Vec<&TargetSlot> {
        let mut out: Vec<&TargetSlot> = Vec::new();
        for slot in self.shown_slots().iter().filter(|s| s.kind == TargetKind::Offset) {
            if !out.iter().any(|o| o.subassembly == slot.subassembly) {
                out.push(slot);
            }
        }
        out
    }

    /// The rule of the subassembly `h` in the shown region.
    pub fn shown_rule(&self, h: u64) -> Option<&Rule> {
        self.shown_region()?;
        self.rules.iter().find(|c| (c.baseline, c.region) == self.region && c.subassembly == h)
    }

    /// Puts the string `line` as the `which` string of the subassembly `h`
    /// in the shown region.
    pub fn set_crossfall_string(&mut self, h: u64, which: usize, line: u64) {
        if self.shown_region().is_none() {
            return;
        }
        let (b, r) = self.region;
        let at = self.rules.iter().position(|c| (c.baseline, c.region) == (b, r) && c.subassembly == h);
        let at = at.unwrap_or_else(|| {
            self.rules.push(Rule { baseline: b, region: r, subassembly: h, lines: [None, None] });
            self.rules.len() - 1
        });
        if let Some(slot) = self.rules[at].lines.get_mut(which) {
            *slot = Some(line);
        }
    }

    fn set_target(&mut self, slot: usize, objects: Vec<u64>) {
        let Some(slot) = self.shown_slots().get(slot).cloned() else { return };
        let Some(r) = self.shown_region_mut() else { return };
        let same = |t: &RegionTarget| t.subassembly == slot.subassembly && t.kind == slot.kind;
        if objects.is_empty() {
            r.targets.retain(|t| !same(t));
        } else if let Some(t) = r.targets.iter_mut().find(|t| same(t)) {
            t.objects = objects;
        } else {
            // The record's flag is the other way round: set, the nearest.
            r.targets.push(RegionTarget { subassembly: slot.subassembly, name: slot.name, kind: slot.kind, objects, farthest: slot.kind != TargetKind::Surface });
        }
    }

    pub fn update(&mut self, msg: CorridorPropertiesMsg) {
        use CorridorPropertiesMsg as M;
        self.error = None;
        let frequency = |s: &mut Self, set: &dyn Fn(&mut RegionFrequency)| {
            if let Some(r) = s.shown_region_mut() {
                set(&mut r.frequency);
            }
        };
        match msg {
            M::Region(b, r) => match self.take() {
                Ok(()) => {
                    self.region = (b, r);
                    self.show();
                }
                Err(e) => self.error = Some(e),
            },
            M::Name(v) => self.fields.name = v,
            M::Start(v) => self.fields.start = v,
            M::End(v) => self.fields.end = v,
            M::Tangents(v) => self.fields.tangents = v,
            M::Curves(v) => self.fields.curves = v,
            M::Spirals(v) => self.fields.spirals = v,
            M::ProfileCurves(v) => self.fields.profile_curves = v,
            M::MidOrdinate(v) => self.fields.mid_ordinate = v,
            M::Assembly((_, h)) => {
                let place = self.region;
                if let Some(r) = self.shown_region_mut().filter(|r| r.assembly != h) {
                    r.assembly = h;
                    // The targets were the old assembly's, and so are its
                    // crossfall rules.
                    r.targets.clear();
                    self.rules.retain(|c| (c.baseline, c.region) != place);
                }
            }
            M::CurveStations(v) => frequency(self, &|f| f.curves = v),
            M::Tick(which, on) => frequency(self, &|f| match which {
                Tick::Horizontal => f.at_horizontal_geometry_points = on,
                Tick::Superelevation => f.at_superelevation_critical_points = on,
                Tick::Profile => f.at_profile_geometry_points = on,
                Tick::HighLow => f.at_profile_high_low_points = on,
                Tick::TargetCorners => f.at_offset_target_geometry_points = on,
                Tick::TargetEnds => f.adjacent_to_offset_target_start_end = on,
            }),
            M::Split => {
                if let Err(e) = self.take() {
                    self.error = Some(e);
                    return;
                }
                let (b, r) = self.region;
                let Some(line) = self.now.baselines.get_mut(b) else { return };
                let name = (1..).map(|n| format!("Region ({n})")).find(|n| !line.regions.iter().any(|r| r.name == *n));
                if let Some(own) = line.regions.get_mut(r) {
                    let middle = ((own.start + own.end) / 2.0 * 1e3).round() / 1e3;
                    let next = CorridorRegion { name: name.unwrap_or_default(), start: middle, ..own.clone() };
                    own.end = middle;
                    // Both halves keep the rules; those after move on one.
                    for c in self.rules.iter_mut().filter(|c| c.baseline == b && c.region > r) {
                        c.region += 1;
                    }
                    let halves: Vec<Rule> = self.rules.iter().filter(|c| (c.baseline, c.region) == (b, r)).map(|c| Rule { region: r + 1, ..c.clone() }).collect();
                    self.rules.extend(halves);
                    line.regions.insert(r + 1, next);
                    self.region = (b, r + 1);
                    self.show();
                }
            }
            M::Remove => {
                let (b, r) = self.region;
                if let Some(line) = self.now.baselines.get_mut(b).filter(|l| l.regions.len() > 1 && r < l.regions.len()) {
                    line.regions.remove(r);
                    self.rules.retain(|c| (c.baseline, c.region) != (b, r));
                    for c in self.rules.iter_mut().filter(|c| c.baseline == b && c.region > r) {
                        c.region -= 1;
                    }
                    self.region = (b, r.saturating_sub(1));
                    self.show();
                }
            }
            M::Surface(slot, (_, h)) => self.set_target(slot, vec![h]),
            M::Lines(slot) => {
                let lines = self.shown_slots().get(slot).map(|s| self.selected(s.kind));
                self.set_target(slot, lines.unwrap_or_default());
            }
            M::Clear(slot) => self.set_target(slot, Vec::new()),
            M::CrossfallClear(h) => {
                let place = self.region;
                self.rules.retain(|c| !((c.baseline, c.region) == place && c.subassembly == h));
            }
            // The app steps aside for the pick.
            M::CrossfallPick(..) | M::GonePick(_) | M::GoneZoom(_) => {}
            // The targets and rules keep the gone line: the ticked ones are
            // put in its place only in what Apply writes.
            M::GoneChoose(gone, line) => {
                if let Some(row) = self.gone.iter_mut().find(|r| r.handle == gone) {
                    row.chosen = Some(line);
                }
            }
            M::GoneUse(gone, on) => {
                if let Some(row) = self.gone.iter_mut().find(|r| r.handle == gone && r.chosen.is_some()) {
                    row.used = on;
                }
            }
            M::Farthest(slot, on) => {
                let Some(slot) = self.shown_slots().get(slot).cloned() else { return };
                if let Some(t) = self.shown_region_mut().and_then(|r| r.targets.iter_mut().find(|t| t.subassembly == slot.subassembly && t.kind == slot.kind)) {
                    t.farthest = !on;
                }
            }
            M::Corridor(_) | M::Apply => {}
        }
    }
}

fn msg(m: CorridorPropertiesMsg) -> Message {
    Message::CorridorProperties(m)
}

/// `name`, or what stands for one the record leaves empty.
fn called(name: &str, other: impl Fn() -> String) -> String {
    if name.is_empty() { other() } else { name.to_string() }
}

const MODES: [CurveStations; 3] = [CurveStations::AtIncrement, CurveStations::ByCurvature, CurveStations::Both];

fn mode_name(m: &CurveStations) -> String {
    match m {
        CurveStations::AtIncrement => t!("At an increment"),
        CurveStations::ByCurvature => t!("By curvature"),
        CurveStations::Both => t!("Both"),
    }
    .into_owned()
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use CorridorPropertiesMsg as M;
    let fixed = |w: f32| match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(w),
    };
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let open = state.locked.is_none();
    let field = |caption: &'static str, value: &str, on: fn(String) -> CorridorPropertiesMsg| {
        let input = text_input("", value).padding([4, 8]).size(12).width(fixed(200.0));
        row![label(caption), if open { input.on_input(move |v| msg(on(v))) } else { input }].spacing(8).align_y(iced::Center)
    };
    let named = |list: &[Named], h: u64| list.iter().find(|n| n.1 == h).cloned();
    let choose = |caption: String, chosen: Option<Named>, list: Vec<Named>, on: Box<dyn Fn(Named) -> Message>| {
        row![text(caption).size(12).width(150), pick_list(chosen, list, |n: &Named| n.0.clone()).on_select(on).placeholder(t!("Choose").into_owned()).text_size(12).width(fixed(200.0))].spacing(8).align_y(iced::Center)
    };
    let note = |s: String| text(s).size(11).style(muted_style).width(fixed(360.0));

    let top = choose(t!("Corridor").into_owned(), state.corridor.clone(), state.corridors.clone(), Box::new(|n| msg(M::Corridor(n))));
    // Everything between the corridor list and the buttons scrolls: the
    // buttons stay in reach on a small screen.
    let mut page = column![].spacing(8).padding(iced::Padding { right: 14.0, ..iced::Padding::ZERO });
    if let Some(why) = &state.locked {
        page = page.push(note(why.clone()));
    }
    if !state.gone.is_empty() {
        page = page.push(text(t!("Lines it follows that are gone")).size(13));
        page = page.push(note(t!("It keeps the shape it was last built with. Tick a line to put it in the place of the one gone; Apply puts in all that are ticked.").into_owned()));
    }
    for row in &state.gone {
        let g = row.handle;
        page = page.push(text(row.name.clone()).size(12));
        page = page.push(note(row.place.clone()));
        if row.candidates.is_empty() {
            page = page.push(note(t!("No line known by that name is in the drawing: pick one.").into_owned()));
        } else if row.candidates.len() > 1 && row.chosen.is_none() {
            page = page.push(note(t!("Several lines are known by that name: choose one.").into_owned()));
        }
        for (line, told) in &row.candidates {
            let l = *line;
            let pick = iced::widget::radio(told.clone(), l, row.chosen, move |c| msg(M::GoneChoose(g, c))).size(14).text_size(12);
            page = page.push(row![pick, dialog_button_styled_opt(t!("Zoom"), Some(msg(M::GoneZoom(l))), button::secondary)].spacing(8).align_y(iced::Center));
        }
        let tick = checkbox(row.used).label(t!("Put it in the place of the one gone")).size(14).text_size(12);
        let tick = if open && row.chosen.is_some() { tick.on_toggle(move |v| msg(M::GoneUse(g, v))) } else { tick };
        page = page.push(row![tick, dialog_button_styled_opt(t!("Pick"), open.then(|| msg(M::GonePick(g))), button::secondary)].spacing(8).align_y(iced::Center));
    }
    let mut list = column![].spacing(2);
    for (b, line) in state.now.baselines.iter().enumerate() {
        list = list.push(text(called(&line.name, || crate::tf!("Baseline {}", b + 1).into_owned())).size(12));
        for (r, region) in line.regions.iter().enumerate() {
            let words = format!("{}   {} – {}", called(&region.name, || crate::tf!("Region {}", r + 1).into_owned()), shown(region.start), shown(region.end));
            let style = crate::ui::style::form::button_style(state.region == (b, r));
            list = list.push(button(text(words).size(12)).on_press(msg(M::Region(b, r))).padding([3, 10]).width(fixed(360.0)).style(style));
        }
    }
    page = page.push(list);
    let several = state.now.baselines.get(state.region.0).is_some_and(|l| l.regions.len() > 1);
    page = page.push(
        row![
            dialog_button_styled_opt(t!("Split region"), (open && state.shown_region().is_some()).then(|| msg(M::Split)), button::secondary),
            dialog_button_styled_opt(t!("Remove region"), (open && several).then(|| msg(M::Remove)), button::secondary),
        ]
        .spacing(8),
    );
    if let Some(region) = state.shown_region() {
        let (f, q) = (&state.fields, &region.frequency);
        page = page
            .push(field("Region name", &f.name, M::Name))
            .push(field("Start station", &f.start, M::Start))
            .push(field("End station", &f.end, M::End))
            .push(choose(t!("Assembly").into_owned(), named(&state.assemblies, region.assembly), if open { state.assemblies.clone() } else { Vec::new() }, Box::new(|n| msg(M::Assembly(n)))))
            .push(text(t!("Frequency")).size(13))
            .push(field("Along tangents", &f.tangents, M::Tangents))
            .push(field("Along curves", &f.curves, M::Curves))
            .push(field("Along spirals", &f.spirals, M::Spirals))
            .push(field("Along vertical curves", &f.profile_curves, M::ProfileCurves))
            .push(row![label("Stations on curves"), pick_list(Some(q.curves), if open { MODES.to_vec() } else { Vec::new() }, mode_name).on_select(|m| msg(M::CurveStations(m))).text_size(12).width(fixed(200.0))].spacing(8).align_y(iced::Center));
        if q.curves != CurveStations::AtIncrement {
            page = page.push(field("Mid-ordinate", &f.mid_ordinate, M::MidOrdinate));
        }
        let ticks: [(Tick, bool, &'static str); 6] = [
            (Tick::Horizontal, q.at_horizontal_geometry_points, "At the alignment's geometry points"),
            (Tick::Superelevation, q.at_superelevation_critical_points, "At superelevation critical points"),
            (Tick::Profile, q.at_profile_geometry_points, "At the profile's geometry points"),
            (Tick::HighLow, q.at_profile_high_low_points, "At the profile's high and low points"),
            (Tick::TargetCorners, q.at_offset_target_geometry_points, "At the corners of width targets"),
            (Tick::TargetEnds, q.adjacent_to_offset_target_start_end, "Beside the ends of width targets"),
        ];
        for (which, on, caption) in ticks {
            let tick = checkbox(on).label(t!(caption)).size(14).text_size(12);
            page = page.push(if open { tick.on_toggle(move |v| msg(M::Tick(which, v))) } else { tick });
        }
        page = page.push(text(t!("Targets")).size(13));
        let slots = state.shown_slots();
        if slots.is_empty() {
            page = page.push(note(t!("No part of this assembly takes a width or surface target.").into_owned()));
        }
        if open && slots.iter().any(|s| s.kind == TargetKind::Offset) {
            page = page.push(note(crate::tf!("For a width target, select its lines, polylines or alignments in the drawing before opening this panel: {} selected.", state.selected(TargetKind::Offset).len()).into_owned()));
        }
        if open && slots.iter().any(|s| s.kind == TargetKind::Elevation) {
            page = page.push(note(crate::tf!("A level target takes 3D polylines or feature lines selected the same way: {} selected.", state.levels.len()).into_owned()));
        }
        for (i, slot) in slots.iter().enumerate() {
            let target = region.targets.iter().find(|t| t.subassembly == slot.subassembly && t.kind == slot.kind);
            let clear = || dialog_button_styled_opt(t!("Clear"), (open && target.is_some()).then(|| msg(M::Clear(i))), button::secondary);
            if slot.kind == TargetKind::Surface {
                let chosen = target.and_then(|t| named(&state.surfaces, *t.objects.first()?));
                let surfaces = if open { state.surfaces.clone() } else { Vec::new() };
                page = page.push(choose(crate::tf!("{}: surface", slot.part).into_owned(), chosen, surfaces, Box::new(move |n| msg(M::Surface(i, n)))).push(clear()));
            } else {
                let count = target.map_or(0, |t| t.objects.len());
                let caption = match slot.kind {
                    TargetKind::Elevation => crate::tf!("{}: level", slot.part),
                    _ => crate::tf!("{}: width", slot.part),
                };
                page = page.push(
                    row![
                        text(caption.into_owned()).size(12).width(150),
                        text(crate::tf!("{} line(s)", count).into_owned()).size(12).width(80),
                        dialog_button_styled_opt(t!("Use selected"), (open && !state.selected(slot.kind).is_empty()).then(|| msg(M::Lines(i))), button::secondary),
                        clear(),
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                );
                if let Some(t) = target.filter(|t| t.objects.len() > 1) {
                    let tick = checkbox(!t.farthest).label(t!("To the farthest of the lines")).size(14).text_size(12);
                    page = page.push(if open { tick.on_toggle(move |v| msg(M::Farthest(i, v))) } else { tick });
                }
            }
        }
        let strips = state.strips();
        if !strips.is_empty() {
            page = page.push(text(t!("Crossfall from two strings")).size(13));
            page = page.push(note(t!("The top of a lane or strip carries on at the slope between two strings, worked out at every section. A level target on its edge counts where its line is; the two strings count over superelevation and the assembly's own slope.").into_owned()));
        }
        for strip in strips {
            let h = strip.subassembly;
            let rule = state.shown_rule(h);
            page = page.push(text(crate::tf!("{}: crossfall", strip.part).into_owned()).size(12));
            for (which, caption) in [(0, "First string"), (1, "Second string")] {
                let line = rule.and_then(|c| c.lines[which]);
                let called = line.map_or_else(|| t!("Not picked").into_owned(), |l| state.string_names.get(&l).cloned().unwrap_or_else(|| format!("{l:X}")));
                page = page.push(
                    row![
                        text(t!(caption)).size(12).width(150),
                        text(called).size(12).width(fixed(140.0)),
                        dialog_button_styled_opt(t!("Pick"), open.then(|| msg(M::CrossfallPick(h, which))), button::secondary),
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                );
            }
            page = page.push(row![dialog_button_styled_opt(t!("Clear"), (open && rule.is_some()).then(|| msg(M::CrossfallClear(h))), button::secondary)]);
            if let Some(said) = rule.and_then(|_| state.start_slopes.get(&h)) {
                page = page.push(note(said.clone()));
            }
        }
        if state.rules.iter().any(|c| c.baseline == state.region.0) {
            page = page.push(note(t!("Another program shows the sections as they were saved here; if it rebuilds the corridor, the strip goes back to the assembly's own slope.").into_owned()));
        }
        let known = |t: &&RegionTarget| slots.iter().any(|s| s.subassembly == t.subassembly && s.kind == t.kind);
        let others = region.targets.iter().filter(|t| !known(t)).count();
        if others > 0 {
            page = page.push(note(crate::tf!("{} other target(s) of this region are kept as they are.", others).into_owned()));
        }
    }
    let problem = state.error.clone().or_else(|| state.request().err().filter(|_| open));
    let mut foot = column![].spacing(8);
    if let Some(e) = problem {
        foot = foot.push(text(e).size(11).style(text::danger).width(fixed(360.0)));
    }
    let body = scrollable(page).height(if sizing.height == Fill { Fill } else { iced::Length::Shrink });
    column![top, body, foot.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(
                    (open && state.changed()).then(|| msg(M::Apply))
                ),
                button::primary
            )
        ]
        .spacing(8),
    )]
    .spacing(8)
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::classes::aec::civil::CorridorBaseline;

    fn panel() -> State {
        let region = CorridorRegion { name: "Region (1)".into(), assembly: 10, start: 0.0, end: 100.0, frequency: RegionFrequency::default(), targets: vec![] };
        let line = CorridorBaseline { name: "Baseline (1)".into(), feature_line: 0, alignment: 1, profile: 2, regions: vec![region], stations: vec![], built: false };
        let now = CorridorDefinition { name: "C".into(), baselines: vec![line], ..CorridorDefinition::default() };
        let slot = |subassembly, name: &str, kind| TargetSlot { subassembly, part: "Part".into(), name: name.into(), kind };
        let slots = HashMap::from([(10, vec![slot(11, "TargetHA", TargetKind::Offset), slot(12, "TargetDTM", TargetKind::Surface), slot(11, "TargetVA", TargetKind::Elevation)])]);
        let mut s = State { was: Some(Arc::new(now.clone())), now, slots, ranges: vec![Some((0.0, 100.0))], lines: vec![7, 8], levels: vec![8], ..State::default() };
        s.show();
        s
    }

    #[test]
    fn a_split_region_covers_what_it_did_and_one_removed_leaves_its_stretch() {
        use CorridorPropertiesMsg as M;
        let mut s = panel();
        assert!(!s.changed());
        s.update(M::Split);
        let found = |s: &State| s.request().unwrap().baselines[0].regions.iter().map(|r| (r.name.clone(), r.start, r.end)).collect::<Vec<_>>();
        assert_eq!(found(&s), [("Region (1)".into(), 0.0, 50.0), ("Region (2)".into(), 50.0, 100.0)]);
        assert_eq!(s.region, (0, 1), "the new one is shown");
        s.update(M::Start("40".into()));
        assert!(s.request().unwrap_err().contains("overlap"));
        s.update(M::Start("60".into()));
        s.update(M::Tangents("5".into()));
        // Another region is shown only once this one's fields are taken.
        s.update(M::Region(0, 0));
        assert_eq!((s.fields.end.as_str(), s.now.baselines[0].regions[1].frequency.along_tangents), ("50", 5.0));
        s.update(M::Remove);
        assert_eq!(found(&s), [("Region (2)".into(), 60.0, 100.0)]);
        s.update(M::Remove);
        assert_eq!(found(&s).len(), 1, "the last one stays");
    }

    #[test]
    fn wrong_fields_are_said_and_not_taken() {
        use CorridorPropertiesMsg as M;
        for (field, said) in [(M::Start("x".into()), "not a number"), (M::End("120".into()), "between stations"), (M::End("0".into()), "end after"), (M::Tangents("0".into()), "more than zero"), (M::Name(" ".into()), "name")] {
            let mut s = panel();
            s.update(field);
            assert!(s.request().unwrap_err().contains(said), "{said}");
            assert!(!s.changed());
        }
    }

    #[test]
    fn targets_are_set_cleared_and_go_with_their_assembly() {
        use CorridorPropertiesMsg as M;
        let mut s = panel();
        s.update(M::Lines(0));
        s.update(M::Surface(1, ("Ground".into(), 9)));
        let t = &s.shown_region().unwrap().targets;
        assert_eq!((t[0].objects.as_slice(), t[0].farthest, t[1].objects.as_slice()), (&[7, 8][..], true, &[9][..]));
        s.update(M::Farthest(0, true));
        assert!(!s.shown_region().unwrap().targets[0].farthest);
        // A level target of the same part, to the line that has levels.
        s.update(M::Lines(2));
        let t = &s.shown_region().unwrap().targets;
        assert_eq!((t[0].objects.len(), t[2].subassembly, t[2].kind, t[2].objects.as_slice(), t[2].farthest), (2, 11, TargetKind::Elevation, &[8][..], true));
        s.update(M::Clear(1));
        s.update(M::Clear(2));
        assert_eq!(s.shown_region().unwrap().targets.len(), 1);
        s.update(M::Assembly(("Other".into(), 20)));
        assert!(s.shown_region().unwrap().targets.is_empty() && s.changed());
    }

    #[test]
    fn a_gone_line_is_put_in_only_when_ticked_and_taken_back_when_not() {
        use CorridorPropertiesMsg as M;
        let mut s = panel();
        s.update(M::Lines(0));
        s.set_crossfall_string(11, 0, 7);
        s.set_crossfall_string(11, 1, 31);
        let was = written(&s);
        s.gone = vec![GoneRow { handle: 7, candidates: vec![(40, "A".into()), (41, "B".into())], ..GoneRow::default() }];
        s.update(M::GoneUse(7, true));
        assert_eq!(written(&s), was, "nothing chosen, nothing put in");
        s.update(M::GoneChoose(7, 40));
        assert_eq!(written(&s), was, "chosen, not ticked");
        s.update(M::GoneUse(7, true));
        assert_eq!(written(&s), (vec![40, 8], vec![[40, 31]]));
        s.update(M::GoneChoose(7, 41));
        assert_eq!(written(&s), (vec![41, 8], vec![[41, 31]]));
        s.update(M::GoneUse(7, false));
        assert_eq!(written(&s), was, "untick takes it back");
        // Put in where the rule's other string is: the two must still be two.
        s.update(M::GoneChoose(7, 31));
        s.update(M::GoneUse(7, true));
        assert!(s.request_rules(&s.request().unwrap()).unwrap_err().contains("must be two"));
        s.choose_picked(7, 50, "Picked".into());
        assert_eq!((s.gone[0].chosen, s.gone[0].candidates.len()), (Some(50), 3));
    }

    /// What Apply would write: the width target's lines and the rule's.
    fn written(s: &State) -> (Vec<u64>, Vec<[u64; 2]>) {
        let now = s.request().unwrap();
        let rules = s.request_rules(&now).unwrap().iter().map(|c| c.lines).collect();
        (now.baselines[0].regions[0].targets[0].objects.clone(), rules)
    }

    /// Only the gone line is ever put back or swapped: a line the corridor
    /// already follows, chosen and then unticked, stays where it was; two
    /// gone lines given the same new one, and a choice changed while
    /// ticked, each touch only their own.
    #[test]
    fn untick_puts_back_only_the_gone_line() {
        use CorridorPropertiesMsg as M;
        let row = |handle, candidates: &[u64]| GoneRow { handle, candidates: candidates.iter().map(|c| (*c, String::new())).collect(), ..GoneRow::default() };
        // Gone 7 and 8 are the width target's; 31 is the rule's already.
        let fresh = || {
            let mut s = panel();
            s.update(M::Lines(0));
            s.set_crossfall_string(11, 0, 30);
            s.set_crossfall_string(11, 1, 31);
            s.gone = vec![row(7, &[31, 40]), row(8, &[40])];
            (s.was, s.rules_was) = (Some(Arc::new(s.now.clone())), s.rules.clone());
            s
        };
        let was = written(&fresh());
        assert_eq!(was, (vec![7, 8], vec![[30, 31]]));

        let mut s = fresh();
        s.update(M::GoneChoose(7, 31));
        s.update(M::GoneUse(7, true));
        assert_eq!(written(&s), (vec![31, 8], vec![[30, 31]]));
        s.update(M::GoneUse(7, false));
        assert_eq!(written(&s), was, "the rule's 31 stays");

        let mut s = fresh();
        for g in [7, 8] {
            s.update(M::GoneChoose(g, 40));
            s.update(M::GoneUse(g, true));
        }
        assert_eq!(written(&s).0, [40, 40]);
        s.update(M::GoneUse(7, false));
        assert_eq!(written(&s).0, [7, 40], "8 keeps its new line");

        let mut s = fresh();
        s.update(M::GoneChoose(7, 40));
        s.update(M::GoneUse(7, true));
        s.update(M::GoneChoose(7, 31));
        assert_eq!(written(&s), (vec![31, 8], vec![[30, 31]]));
        s.update(M::GoneUse(7, false));
        assert_eq!(written(&s), was);
        assert!(!s.changed(), "nothing left to write");
    }

    #[test]
    fn a_crossfall_is_picked_kept_by_its_region_and_cleared() {
        use CorridorPropertiesMsg as M;
        let mut s = panel();
        assert_eq!(s.strips().iter().map(|p| p.subassembly).collect::<Vec<_>>(), [11], "the part with a width slot");
        s.set_crossfall_string(11, 0, 30);
        assert!(s.request_rules(&s.request().unwrap()).unwrap_err().contains("both strings"));
        assert!(!s.changed(), "half a rule is not written");
        s.set_crossfall_string(11, 1, 30);
        assert!(s.request_rules(&s.request().unwrap()).unwrap_err().contains("must be two"));
        s.set_crossfall_string(11, 1, 31);
        let rule = Crossfall { baseline: 0, region: 0, subassembly: 11, lines: [30, 31] };
        assert_eq!(s.request_rules(&s.request().unwrap()), Ok(vec![rule]));
        assert!(s.changed());
        // Split: both halves keep it. Renamed: it stays with its region.
        s.update(M::Split);
        s.update(M::Name("East".into()));
        s.update(M::Region(0, 0));
        let now = s.request().unwrap();
        assert_eq!(s.request_rules(&now), Ok(vec![rule, Crossfall { region: 1, ..rule }]));
        // The first removed: the second, now first, keeps its own.
        s.update(M::Remove);
        let now = s.request().unwrap();
        assert_eq!(s.request_rules(&now), Ok(vec![Crossfall { region: 0, ..rule }]));
        // Cleared, or gone with the assembly.
        s.update(M::CrossfallClear(11));
        assert!(s.rules.is_empty());
        s.set_crossfall_string(11, 0, 30);
        s.update(M::Assembly(("Other".into(), 20)));
        assert!(s.rules.is_empty());
    }

    /// A rule stays with its region, not with a name: renamed to the name of
    /// another region for a while, then to a third, each region keeps its own.
    #[test]
    fn a_rule_stays_with_its_region_when_names_are_swapped() {
        use CorridorPropertiesMsg as M;
        let mut s = panel();
        s.update(M::Split);
        s.set_crossfall_string(11, 0, 32);
        s.set_crossfall_string(11, 1, 33);
        s.update(M::Region(0, 0));
        s.set_crossfall_string(11, 0, 30);
        s.set_crossfall_string(11, 1, 31);
        s.update(M::Name("Region (2)".into()));
        s.update(M::Region(0, 1));
        assert_eq!(s.shown_rule(11).map(|r| r.lines), Some([Some(32), Some(33)]), "the other region shows its own");
        s.update(M::Region(0, 0));
        s.update(M::Name("East".into()));
        s.update(M::Region(0, 1));
        let mut rules = s.request_rules(&s.request().unwrap()).unwrap();
        rules.sort_by_key(|r| r.region);
        let rule = |region, lines| Crossfall { baseline: 0, region, subassembly: 11, lines };
        assert_eq!(rules, [rule(0, [30, 31]), rule(1, [32, 33])]);
    }
}
