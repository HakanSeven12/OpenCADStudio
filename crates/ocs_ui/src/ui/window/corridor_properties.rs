//! The EDITCORRIDORPROPERTIES panel: a corridor's regions with their
//! stations and assembly, how often each applies it, and its targets.
//! Apply writes them all as one undo step.

use std::collections::HashMap;
use std::sync::Arc;

use document::classes::aec::civil::{CorridorDefinition, CorridorRegion, CurveStations, RegionFrequency, RegionTarget, TargetKind};
use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Element, Fill};

use crate::entities::corridor_edit::TargetSlot;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};

/// An object of the drawing as a list offers it: its name and handle.
pub type Named = (String, u64);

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
    Farthest(usize, bool),
    Clear(usize),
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
        Ok(now)
    }

    /// Whether Apply has something to write.
    pub fn changed(&self) -> bool {
        self.request().is_ok_and(|now| self.was.as_ref().is_some_and(|was| **was != now))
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
                if let Some(r) = self.shown_region_mut().filter(|r| r.assembly != h) {
                    r.assembly = h;
                    // The targets were the old assembly's.
                    r.targets.clear();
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
                    line.regions.insert(r + 1, next);
                    self.region = (b, r + 1);
                    self.show();
                }
            }
            M::Remove => {
                let (b, r) = self.region;
                if let Some(line) = self.now.baselines.get_mut(b).filter(|l| l.regions.len() > 1 && r < l.regions.len()) {
                    line.regions.remove(r);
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

    let mut page = column![choose(t!("Corridor").into_owned(), state.corridor.clone(), state.corridors.clone(), Box::new(|n| msg(M::Corridor(n))))].spacing(8);
    if let Some(why) = &state.locked {
        page = page.push(note(why.clone()));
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
    page = page.push(scrollable(list).height(iced::Length::Shrink));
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
        let known = |t: &&RegionTarget| slots.iter().any(|s| s.subassembly == t.subassembly && s.kind == t.kind);
        let others = region.targets.iter().filter(|t| !known(t)).count();
        if others > 0 {
            page = page.push(note(crate::tf!("{} other target(s) of this region are kept as they are.", others).into_owned()));
        }
    }
    let problem = state.error.clone().or_else(|| state.request().err().filter(|_| open));
    if let Some(e) = problem {
        page = page.push(text(e).size(11).style(text::danger).width(fixed(360.0)));
    }
    page.push(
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
    )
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
}
