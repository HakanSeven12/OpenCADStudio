// MLEADEREDIT / AIMLEADEREDITADD / AIMLEADEREDITREMOVE / MLEADERALIGN /
// MLEADERCOLLECT commands.
//
// MLEADEREDIT:   pick a multileader → add leaders at arrowhead points, or
//                [Remove leaders] picked leaders; Enter applies the edit.
// MLEADERALIGN:  select multileaders → pick base alignment direction
// MLEADERCOLLECT: select block-content multileaders → pick collection point

use document::entities::{LeaderLine, MultiLeader};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::{DVec3, Vec3};
use ocs_geom::geom2d::{closest_point, Curve, Line};

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::entities::multileader_plane::{coordinates_of, dvec, leveled, vector};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
pub use crate::command::requests::{MLeaderAlignMode, MLeaderCollectLayout};
use crate::command::result::DocumentEdit;

// ── MLEADEREDIT ───────────────────────────────────────────────────────────────

pub const ICON_ADD: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/mleader_add.svg"));

pub fn tool_add() -> ToolDef {
    ToolDef {
        id: "AIMLEADEREDITADD",
        label: "Add Leader",
        icon: ICON_ADD,
        event: ModuleEvent::Command("AIMLEADEREDITADD".to_string()),
    }
}

pub const ICON_REMOVE: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/mleader_remove.svg"));

pub fn tool_remove() -> ToolDef {
    ToolDef {
        id: "AIMLEADEREDITREMOVE",
        label: "Remove Leader",
        icon: ICON_REMOVE,
        event: ModuleEvent::Command("AIMLEADEREDITREMOVE".to_string()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditMode {
    Add,
    Remove,
}

/// One command behind MLEADEREDIT and its add / remove entry points: the
/// picked multileader is edited in a copy and written back in one step.
pub struct MLeaderEditCommand {
    name: &'static str,
    mode: EditMode,
    picked: Option<EntityType>,
    target: Option<(Handle, MultiLeader)>,
    /// Leader lines picked for removal, as (root, line) indices.
    removals: Vec<(usize, usize)>,
    changed: bool,
}

impl MLeaderEditCommand {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            mode: if name == "AIMLEADEREDITREMOVE" {
                EditMode::Remove
            } else {
                EditMode::Add
            },
            picked: None,
            target: None,
            removals: Vec::new(),
            changed: false,
        }
    }

    /// Starts on `ml` (the preselected multileader) instead of asking for one.
    pub fn with_target(mut self, handle: Handle, ml: MultiLeader) -> Self {
        self.target = Some((handle, ml));
        self
    }

    /// The leader line nearest `pick`, when the pick lands on it as its plane is
    /// seen from the front.
    fn leader_at(ml: &MultiLeader, pick: Vector3) -> Option<(usize, usize)> {
        let (level, plane) = leveled(ml);
        let (ml, pick) = (&*level, vector(plane.to_local(dvec(pick))));
        let tolerance = (ml.context.arrowhead_size.max(ml.arrowhead_size) * 1.5).max(1.0e-6);
        ml.context
            .leader_roots
            .iter()
            .enumerate()
            .flat_map(|(root_index, root)| {
                root.lines
                    .iter()
                    .enumerate()
                    .map(move |(line_index, line)| {
                        let mut distance = line
                            .points
                            .windows(2)
                            .map(|segment| point_segment_distance_xy(pick, segment[0], segment[1]))
                            .fold(f64::INFINITY, f64::min);
                        if let Some(last) = line.points.last().copied() {
                            distance = distance
                                .min(point_segment_distance_xy(pick, last, drawn_end(ml, root)));
                        }
                        (root_index, line_index, distance)
                    })
            })
            .filter(|(_, _, distance)| *distance <= tolerance)
            .min_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(root, line, _)| (root, line))
    }

    /// The edited multileader with the picked leaders taken out.
    fn applied(&self) -> Option<(Handle, MultiLeader)> {
        let (handle, ml) = self.target.as_ref()?;
        let mut ml = ml.clone();
        let mut removals = self.removals.clone();
        removals.sort_unstable_by(|a, b| b.cmp(a));
        for (root, line) in removals {
            if let Some(r) = ml.context.leader_roots.get_mut(root) {
                if line < r.lines.len() {
                    r.lines.remove(line);
                }
            }
        }
        ml.context
            .leader_roots
            .retain(|root| !root.lines.is_empty());
        Some((*handle, ml))
    }
}

impl CadCommand for MLeaderEditCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        if self.target.is_none() {
            return crate::tr!("mleader-edit", "select");
        }
        match self.mode {
            EditMode::Add => crate::tr!("mleader-edit", "add"),
            EditMode::Remove => crate::tr!("mleader-edit", "remove"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.target.is_some(), self.mode) {
            (false, _) => Vec::new(),
            (true, EditMode::Add) => vec![CmdOption::new("Remove leaders", "R")],
            (true, EditMode::Remove) => vec![CmdOption::new("Add leaders", "A")],
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.target.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.picked.take() {
            Some(EntityType::MultiLeader(ml)) if !handle.is_null() => {
                self.target = Some((handle, *ml));
                CmdResult::NeedPoint
            }
            Some(_) => CmdResult::ReportError(crate::tr!("mleader-edit", "not-multileader")),
            None => CmdResult::NeedPoint,
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.target.is_some()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.target.as_ref()?;
        let key = text.trim().trim_start_matches('_').to_ascii_uppercase();
        match (self.mode, key.as_str()) {
            (EditMode::Add, "R" | "REMOVE" | "REMOVE LEADERS") => self.mode = EditMode::Remove,
            (EditMode::Remove, "A" | "ADD" | "ADD LEADERS") => self.mode = EditMode::Add,
            _ => {
                return Some(CmdResult::ReportError(
                    t!("Invalid option keyword.").into_owned(),
                ))
            }
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let pick = Vector3::new(pt.x, pt.y, pt.z);
        let mode = self.mode;
        let Some((_, ml)) = self.target.as_mut() else {
            return CmdResult::NeedPoint;
        };
        match mode {
            EditMode::Add => {
                crate::entities::multileader::add_leader_line(ml, pick);
                self.changed = true;
            }
            EditMode::Remove => {
                if let Some(found) = Self::leader_at(ml, pick) {
                    if !self.removals.contains(&found) {
                        self.removals.push(found);
                        self.changed = true;
                    }
                }
            }
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if !self.changed {
            return CmdResult::Cancel;
        }
        let Some((handle, ml)) = self.applied() else {
            return CmdResult::Cancel;
        };
        // Taking out every leader leaves the content on its own.
        let message = (!self.removals.is_empty() && ml.total_leader_line_count() == 0)
            .then(|| crate::tr!("mleader-edit", "none-left"));
        let entity = EntityType::MultiLeader(Box::new(ml));
        match message {
            Some(message) => CmdResult::Edit(DocumentEdit::UpdateEntityAndReport {
                handle,
                entity,
                message,
            }),
            None => CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { handle, entity }),
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let (_, ml) = self.applied()?;
        // Rubber band from the cursor to the landing it would join.
        if self.mode != EditMode::Add {
            return None;
        }
        let mut probe = ml;
        crate::entities::multileader::add_leader_line(&mut probe, Vector3::new(pt.x, pt.y, pt.z));
        let root = probe.context.leader_roots.iter().find(|root| {
            root.lines
                .last()
                .and_then(|line| line.points.first())
                .is_some_and(|p| (p.x - pt.x).abs() < 1e-9 && (p.y - pt.y).abs() < 1e-9)
        })?;
        let cp = drawn_end(&probe, root);
        Some(preview_wire(&[
            pt.as_vec3(),
            Vec3::new(cp.x as f32, cp.y as f32, cp.z as f32),
        ]))
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for MLeaderEditCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::PreviewExtras for MLeaderEditCommand {
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        // The edit so far: the added and the remaining leaders.
        let Some((_, ml)) = self.applied() else {
            return Vec::new();
        };
        ml.context
            .leader_roots
            .iter()
            .flat_map(|root| {
                let cp = drawn_end(&ml, root);
                root.lines.iter().map(move |line| {
                    let mut pts: Vec<Vec3> = line
                        .points
                        .iter()
                        .map(|p| Vec3::new(p.x as f32, p.y as f32, p.z as f32))
                        .collect();
                    pts.push(Vec3::new(cp.x as f32, cp.y as f32, cp.z as f32));
                    preview_wire(&pts)
                })
            })
            .collect()
    }
}

impl crate::command::EntityPickOptions for MLeaderEditCommand {
    fn typed_point_picks_entity(&self) -> bool {
        self.target.is_none()
    }
}

// ── MLEADERALIGN ─────────────────────────────────────────────────────────────

pub const ICON_ALIGN: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/mleader_align.svg"));

pub fn tool_align() -> ToolDef {
    ToolDef {
        id: "MLEADERALIGN",
        label: "Align",
        icon: ICON_ALIGN,
        event: ModuleEvent::Command("MLEADERALIGN".to_string()),
    }
}

thread_local! {
    /// The align mode and spacing carry over to the next MLEADERALIGN.
    static ALIGN_MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}
thread_local! {
    static ALIGN_SPACING: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn align_mode() -> MLeaderAlignMode {
    match ALIGN_MODE.get() {
        1 => MLeaderAlignMode::Distribute,
        2 => MLeaderAlignMode::Parallel,
        3 => MLeaderAlignMode::Spacing,
        _ => MLeaderAlignMode::UseCurrent,
    }
}

fn align_spacing() -> f64 {
    f64::from_bits(ALIGN_SPACING.get())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlignStep {
    Gathering,
    AlignTo,
    Direction,
    Options,
    Spacing,
    SecondPoint,
}

pub struct MLeaderAlignCommand {
    step: AlignStep,
    handles: Vec<Handle>,
    reference: Option<Handle>,
    picked: Option<EntityType>,
    first: Option<DVec3>,
    mode: MLeaderAlignMode,
    spacing: f64,
}

impl Default for MLeaderAlignCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl MLeaderAlignCommand {
    pub fn new() -> Self {
        Self {
            step: AlignStep::Gathering,
            handles: Vec::new(),
            reference: None,
            picked: None,
            first: None,
            mode: align_mode(),
            spacing: align_spacing(),
        }
    }

    fn mode_line(&self) -> String {
        let mode = match self.mode {
            MLeaderAlignMode::UseCurrent => crate::tr!("mleader-align", "mode-current"),
            MLeaderAlignMode::Distribute => crate::tr!("mleader-align", "mode-distribute"),
            MLeaderAlignMode::Parallel => crate::tr!("mleader-align", "mode-parallel"),
            MLeaderAlignMode::Spacing => {
                crate::tr!(
                    "mleader-align",
                    "mode-spacing",
                    value = crate::entities::prompt_values::length(self.spacing)
                )
            }
        };
        crate::tr!("mleader-align", "current-mode", mode = mode)
    }

    /// The step after the selection or an option: where the mode starts.
    fn mode_step(&self) -> AlignStep {
        AlignStep::AlignTo
    }

    fn set_mode(&mut self, mode: MLeaderAlignMode) {
        self.mode = mode;
        ALIGN_MODE.set(mode as u8);
    }

    fn result(&self, from: DVec3, to: DVec3) -> CmdResult {
        CmdResult::Edit(DocumentEdit::AlignMLeaders {
            handles: self.handles.clone(),
            reference: self.reference,
            mode: self.mode,
            spacing: self.spacing,
            from,
            to,
        })
    }
}

impl CadCommand for MLeaderAlignCommand {
    fn name(&self) -> &'static str {
        "MLEADERALIGN"
    }

    fn prompt(&self) -> String {
        match self.step {
            AlignStep::Gathering => crate::tr!("mleader-align", "select"),
            AlignStep::AlignTo if self.mode == MLeaderAlignMode::Distribute => {
                crate::tr!("mleader-align", "first-point")
            }
            AlignStep::AlignTo => crate::tr!("mleader-align", "align-to"),
            AlignStep::Direction => crate::tr!("mleader-align", "direction"),
            AlignStep::SecondPoint => crate::tr!("mleader-align", "second-point"),
            AlignStep::Spacing => crate::tr!(
                "mleader-align",
                "spacing",
                value = crate::entities::prompt_values::length(self.spacing)
            ),
            AlignStep::Options => {
                let current = match self.mode {
                    MLeaderAlignMode::UseCurrent => crate::tr!("mleader-align", "opt-current"),
                    MLeaderAlignMode::Distribute => crate::tr!("mleader-align", "opt-distribute"),
                    MLeaderAlignMode::Parallel => crate::tr!("mleader-align", "opt-parallel"),
                    MLeaderAlignMode::Spacing => crate::tr!("mleader-align", "opt-spacing"),
                };
                crate::tr!("mleader-align", "options", current = current)
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            AlignStep::AlignTo => vec![CmdOption::new("Options", "O")],
            AlignStep::Options => vec![
                CmdOption::new("Distribute", "D"),
                CmdOption::new("make leader segments Parallel", "P"),
                CmdOption::new("specify Spacing", "S"),
                CmdOption::new("Use current spacing", "U"),
            ],
            _ => Vec::new(),
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == AlignStep::AlignTo && self.mode != MLeaderAlignMode::Distribute
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        match self.picked.take() {
            Some(EntityType::MultiLeader(_)) if !handle.is_null() => {
                self.reference = Some(handle);
                if self.mode == MLeaderAlignMode::Parallel {
                    return self.result(pt, pt);
                }
                self.step = AlignStep::Direction;
                CmdResult::NeedPoint
            }
            Some(_) => CmdResult::ReportError(crate::tr!("mleader-edit", "not-multileader")),
            None => CmdResult::NeedPoint,
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            AlignStep::Options | AlignStep::Spacing => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == AlignStep::AlignTo
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let key = text.trim().trim_start_matches('_').to_ascii_uppercase();
        match self.step {
            AlignStep::AlignTo => match key.as_str() {
                "O" | "OPTIONS" => {
                    self.step = AlignStep::Options;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            AlignStep::Options => {
                match key.as_str() {
                    "D" | "DISTRIBUTE" => self.set_mode(MLeaderAlignMode::Distribute),
                    "P" | "PARALLEL" => self.set_mode(MLeaderAlignMode::Parallel),
                    "S" | "SPACING" => {
                        self.step = AlignStep::Spacing;
                        return Some(CmdResult::NeedPoint);
                    }
                    "U" | "USE" | "USE CURRENT SPACING" => {
                        self.set_mode(MLeaderAlignMode::UseCurrent)
                    }
                    _ => {
                        return Some(CmdResult::ReportError(
                            t!("Invalid option keyword.").into_owned(),
                        ))
                    }
                }
                self.step = self.mode_step();
                Some(CmdResult::NeedPoint)
            }
            AlignStep::Spacing => {
                let value = crate::entities::common::parse_typed_length(text.trim())
                    .filter(|v| *v >= 0.0)?;
                self.spacing = value;
                ALIGN_SPACING.set(value.to_bits());
                self.set_mode(MLeaderAlignMode::Spacing);
                self.step = self.mode_step();
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            AlignStep::AlignTo if self.mode == MLeaderAlignMode::Distribute => {
                self.first = Some(pt);
                self.step = AlignStep::SecondPoint;
                CmdResult::NeedPoint
            }
            AlignStep::SecondPoint => {
                let first = self.first.unwrap_or(pt);
                self.result(first, pt)
            }
            AlignStep::Direction => self.result(pt, pt),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            AlignStep::Gathering if self.handles.is_empty() => CmdResult::Cancel,
            AlignStep::Gathering => {
                self.step = self.mode_step();
                CmdResult::ReportMeasurement(self.mode_line())
            }
            AlignStep::Options => {
                self.step = self.mode_step();
                CmdResult::NeedPoint
            }
            AlignStep::Spacing => {
                self.set_mode(MLeaderAlignMode::Spacing);
                self.step = self.mode_step();
                CmdResult::NeedPoint
            }
            _ => CmdResult::Cancel,
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            AlignStep::SecondPoint => {
                let first = self.first?;
                Some(preview_wire(&[first.as_vec3(), pt.as_vec3()]))
            }
            _ => None,
        }
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for MLeaderAlignCommand {
    fn is_selection_gathering(&self) -> bool {
        self.step == AlignStep::Gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        // Each pick adds to the set; Enter ends the selection.
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for MLeaderAlignCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::EntityPickOptions for MLeaderAlignCommand {
    fn typed_point_picks_entity(&self) -> bool {
        self.needs_entity_pick()
    }
}

impl crate::command::SelectionOptions for MLeaderAlignCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        Some(|entity| matches!(entity, EntityType::MultiLeader(_)))
    }
    fn selection_entity_filter_reports(&self) -> bool {
        true
    }
}

// ── MLEADERCOLLECT ────────────────────────────────────────────────────────────

pub const ICON_COLLECT: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/mleader_collect.svg"));

pub fn tool_collect() -> ToolDef {
    ToolDef {
        id: "MLEADERCOLLECT",
        label: "Collect",
        icon: ICON_COLLECT,
        event: ModuleEvent::Command("MLEADERCOLLECT".to_string()),
    }
}

thread_local! {
    /// The layout carries over to the next MLEADERCOLLECT.
    static COLLECT_MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}
thread_local! {
    static COLLECT_WRAP: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
thread_local! {
    static COLLECT_NUMBER: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

fn collect_layout() -> MLeaderCollectLayout {
    match COLLECT_MODE.get() {
        1 => MLeaderCollectLayout::Vertical,
        2 => MLeaderCollectLayout::Wrap(f64::from_bits(
            COLLECT_WRAP.get(),
        )),
        3 => MLeaderCollectLayout::WrapNumber(
            COLLECT_NUMBER.get(),
        ),
        _ => MLeaderCollectLayout::Horizontal,
    }
}

fn store_collect_layout(layout: MLeaderCollectLayout) {
    
    let mode = match layout {
        MLeaderCollectLayout::Horizontal => 0,
        MLeaderCollectLayout::Vertical => 1,
        MLeaderCollectLayout::Wrap(width) => {
            COLLECT_WRAP.set(width.to_bits());
            2
        }
        MLeaderCollectLayout::WrapNumber(count) => {
            COLLECT_NUMBER.set(count);
            3
        }
    };
    COLLECT_MODE.set(mode);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CollectStep {
    Gathering,
    Location,
    WrapWidth,
    WrapNumber,
}

pub struct MLeaderCollectCommand {
    step: CollectStep,
    handles: Vec<Handle>,
    layout: MLeaderCollectLayout,
}

impl Default for MLeaderCollectCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl MLeaderCollectCommand {
    pub fn new() -> Self {
        Self {
            step: CollectStep::Gathering,
            handles: Vec::new(),
            layout: collect_layout(),
        }
    }
}

impl CadCommand for MLeaderCollectCommand {
    fn name(&self) -> &'static str {
        "MLEADERCOLLECT"
    }

    fn prompt(&self) -> String {
        match self.step {
            CollectStep::Gathering => crate::tr!("mleader-align", "select"),
            CollectStep::Location => {
                let current = match self.layout {
                    MLeaderCollectLayout::Horizontal => {
                        crate::tr!("mleader-collect", "horizontal")
                    }
                    MLeaderCollectLayout::Vertical => crate::tr!("mleader-collect", "vertical"),
                    MLeaderCollectLayout::Wrap(_) | MLeaderCollectLayout::WrapNumber(_) => {
                        crate::tr!("mleader-collect", "wrap")
                    }
                };
                crate::tr!("mleader-collect", "location", current = current)
            }
            CollectStep::WrapWidth => {
                let current = match self.layout {
                    MLeaderCollectLayout::WrapNumber(_) => crate::tr!("mleader-collect", "number"),
                    MLeaderCollectLayout::Wrap(width) => {
                        crate::entities::prompt_values::length(width)
                    }
                    _ => crate::entities::prompt_values::length(f64::from_bits(COLLECT_WRAP.get())),
                };
                crate::tr!("mleader-collect", "wrap-width", value = current)
            }
            CollectStep::WrapNumber => crate::tr!(
                "mleader-collect",
                "number-per-row",
                value = COLLECT_NUMBER.get()
                    .to_string()
            ),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            CollectStep::Location => vec![
                CmdOption::new("Vertical", "V"),
                CmdOption::new("Horizontal", "H"),
                CmdOption::new("Wrap", "W"),
            ],
            CollectStep::WrapWidth => vec![CmdOption::new("Number", "N")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            CollectStep::WrapWidth | CollectStep::WrapNumber => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == CollectStep::Location
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let key = text.trim().trim_start_matches('_').to_ascii_uppercase();
        match self.step {
            CollectStep::Location => {
                self.layout = match key.as_str() {
                    "V" | "VERTICAL" => MLeaderCollectLayout::Vertical,
                    "H" | "HORIZONTAL" => MLeaderCollectLayout::Horizontal,
                    "W" | "WRAP" => {
                        self.step = CollectStep::WrapWidth;
                        return Some(CmdResult::NeedPoint);
                    }
                    _ => return None,
                };
                store_collect_layout(self.layout);
                Some(CmdResult::NeedPoint)
            }
            CollectStep::WrapWidth if matches!(key.as_str(), "N" | "NUMBER") => {
                self.step = CollectStep::WrapNumber;
                Some(CmdResult::NeedPoint)
            }
            CollectStep::WrapNumber => {
                let count = crate::entities::entry::parse_entry(
                    text,
                    crate::entities::entry::EntryKind::Count,
                )
                .ok()
                .filter(|n| (1.0..=f64::from(u32::MAX)).contains(n))?;
                let count = count as u32;
                self.layout = MLeaderCollectLayout::WrapNumber(count);
                store_collect_layout(self.layout);
                self.step = CollectStep::Location;
                Some(CmdResult::NeedPoint)
            }
            CollectStep::WrapWidth => {
                let width = crate::entities::common::parse_typed_length(text.trim())
                    .filter(|v| *v >= 0.0)?;
                self.layout = MLeaderCollectLayout::Wrap(width);
                store_collect_layout(self.layout);
                self.step = CollectStep::Location;
                Some(CmdResult::NeedPoint)
            }
            CollectStep::Gathering => None,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.step != CollectStep::Location {
            return CmdResult::NeedPoint;
        }
        CmdResult::Edit(DocumentEdit::CollectMLeaders {
            handles: self.handles.clone(),
            point: pt,
            layout: self.layout,
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Enter with nothing picked ends the command; otherwise it moves
            // on to the location.
            CollectStep::Gathering => {
                if self.handles.is_empty() {
                    return CmdResult::Cancel;
                }
                self.step = CollectStep::Location;
                return CmdResult::NeedPoint;
            }
            // Enter keeps the wrap rule the prompt offered.
            CollectStep::WrapWidth => {
                if !matches!(
                    self.layout,
                    MLeaderCollectLayout::Wrap(_) | MLeaderCollectLayout::WrapNumber(_)
                ) {
                    self.layout = MLeaderCollectLayout::Wrap(f64::from_bits(
                        COLLECT_WRAP.get(),
                    ));
                }
                store_collect_layout(self.layout);
                self.step = CollectStep::Location;
                return CmdResult::NeedPoint;
            }
            CollectStep::WrapNumber => {
                self.layout = MLeaderCollectLayout::WrapNumber(
                    COLLECT_NUMBER.get(),
                );
                store_collect_layout(self.layout);
                self.step = CollectStep::Location;
                return CmdResult::NeedPoint;
            }
            _ => {}
        }
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for MLeaderCollectCommand {
    fn is_selection_gathering(&self) -> bool {
        self.step == CollectStep::Gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        // Each pick adds to the set; Enter ends the selection.
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionOptions for MLeaderCollectCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        Some(|entity| {
            matches!(entity, EntityType::MultiLeader(ml)
                if ml.content_type == document::entities::LeaderContentType::Block)
        })
    }
    fn selection_entity_filter_reports(&self) -> bool {
        true
    }
}

fn preview_wire(pts: &[Vec3]) -> WireModel {
    WireModel {
        bg_adapt: None,
        point_marker: None,
        world_width: 0.0,
        display_visible: true,
        snap_only: false,
        plot_visible: true,
        fill_is_3d: false,
        fill_is_2d_solid: false,
        render_instance: None,
        dash_from_start: false,
        name: "mleader_edit_preview".into(),
        color: WireModel::CYAN,
        selected: false,
        line_weight_px: 1.0,
        aci: 0,
        aabb: WireModel::UNBOUNDED_AABB,
        plinegen: true,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: pts.iter().map(|p| [p.x, p.y, p.z]).collect(),
            points_low: Default::default(),
            key_vertices: vec![],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Where the lines of a root end as they are drawn.
fn drawn_end(ml: &MultiLeader, root: &document::entities::LeaderRoot) -> Vector3 {
    crate::entities::multileader::leader_end(ml, root, 1.0)
}

fn point_segment_distance_xy(point: Vector3, start: Vector3, end: Vector3) -> f64 {
    closest_point(
        &Curve::Line(Line {
            start: [start.x, start.y],
            end: [end.x, end.y],
        }),
        [point.x, point.y],
    )
    .distance
}

/// How far `point` is from a multileader's leader lines and landings, the
/// parts a pick box catches: in plan, or in space when its plane stands or
/// slopes, as for the other objects.
pub fn mleader_pick_distance(ml: &MultiLeader, point: Vector3) -> f64 {
    use crate::entities::multileader::{draws_landing, landing_end, leader_end};
    let in_plan = coordinates_of(ml).z.cross(DVec3::Z).length_squared() < 1e-12;
    let to_segment = |start: Vector3, end: Vector3| {
        let [start, end, point] = [start, end, point].map(|at| {
            let at = dvec(at);
            if in_plan { at.with_z(0.0) } else { at }
        });
        let along = end - start;
        let part = (point - start).dot(along) / along.length_squared().max(1e-24);
        (start + along * part.clamp(0.0, 1.0)).distance(point)
    };
    let mut distance = f64::INFINITY;
    for root in &ml.context.leader_roots {
        if draws_landing(ml, root) {
            let end = landing_end(ml, root, 1.0);
            distance = distance.min(to_segment(root.connection_point, end));
        }
        for line in &root.lines {
            for segment in line.points.windows(2) {
                distance = distance.min(to_segment(segment[0], segment[1]));
            }
            if let Some(last) = line.points.last().copied() {
                distance = distance.min(to_segment(last, leader_end(ml, root, 1.0)));
            }
        }
    }
    distance
}

// Silence unused-import warning for MultiLeader and LeaderLine if not used in all paths
fn _uses_ml_types(_ml: &MultiLeader, _ll: &LeaderLine) {}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["MLEADEREDIT", "AIMLEADEREDITADD", "AIMLEADEREDITREMOVE"]
}); // MLeaderEditCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["MLEADERALIGN"]
}); // MLeaderAlignCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["MLEADERCOLLECT"]
}); // MLeaderCollectCommand

inventory::submit!(crate::command::CommandStart::new(&["MLEADERALIGN"], || {
    Box::new(MLeaderAlignCommand::new())
}));

inventory::submit!(crate::command::CommandStart::new(
    &["MLEADERCOLLECT"],
    || Box::new(MLeaderCollectCommand::new())
));

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// MLEADERCOLLECT reads its wrap number as a count.
    #[test]
    fn mleadercollect_reads_its_wrap_number() {
        let mut command = MLeaderCollectCommand::new();
        command.step = CollectStep::WrapNumber;
        let _ = command.on_text_input("=2*3");
        assert!(matches!(
            command.layout,
            MLeaderCollectLayout::WrapNumber(6)
        ));
        command.step = CollectStep::WrapNumber;
        let _ = command.on_text_input("2.5");
        assert!(
            matches!(command.layout, MLeaderCollectLayout::WrapNumber(6)),
            "not a whole number"
        );
    }
}

#[cfg(test)]
mod pick_tests {
    use super::*;

    /// A leader is picked where it is drawn: along its landing, or on its way
    /// to the end of a landing that is switched off.
    #[test]
    fn a_leader_is_picked_where_it_is_drawn() {
        let mut ml = MultiLeader::with_text("NOTE", Vector3::ZERO, vec![Vector3::new(-10.0, 10.0, 0.0)]);
        let root = &mut ml.context.leader_roots[0];
        root.direction = Vector3::new(1.0, 0.0, 0.0);
        root.landing_distance = 10.0;
        let on_the_landing = Vector3::new(4.0, 0.0, 0.0);
        let on_the_way_to_its_end = Vector3::new(0.0, 5.0, 0.0);
        assert!(mleader_pick_distance(&ml, on_the_landing) < 1e-9);
        assert!(mleader_pick_distance(&ml, on_the_way_to_its_end) > 3.0);
        ml.enable_dogleg = false;
        assert!(mleader_pick_distance(&ml, on_the_landing) > 2.0);
        assert!(mleader_pick_distance(&ml, on_the_way_to_its_end) < 1e-9);
    }

    /// The leaders of a label in an elevation are told apart by how high they
    /// are, which is not seen from above.
    #[test]
    fn a_leader_of_an_elevation_is_picked_in_its_plane() {
        use crate::entities::transform::WorkingPlane;
        let arrow = |up: f64| Vector3::new(-30.0, up, 0.0);
        let mut ml = MultiLeader::with_text("NOTE", Vector3::ZERO, vec![arrow(10.0)]);
        ml.context.leader_roots[0].create_line(vec![arrow(40.0)]);
        let elevation = WorkingPlane::new(DVec3::ZERO, DVec3::X, DVec3::Z);
        let placed = elevation.place_entity(EntityType::MultiLeader(Box::new(ml)));
        let EntityType::MultiLeader(ml) = placed else {
            panic!("still a label");
        };
        let higher = Vector3::new(-30.0, 0.0, 40.0);
        assert_eq!(MLeaderEditCommand::leader_at(&ml, higher), Some((0, 1)));
        assert!(mleader_pick_distance(&ml, higher) < 1e-9);
        let below = Vector3::new(-15.0, 0.0, -20.0);
        assert!(mleader_pick_distance(&ml, below) > 10.0);
        let in_front = Vector3::new(-30.0, -500.0, 40.0);
        assert!((mleader_pick_distance(&ml, in_front) - 500.0).abs() < 1e-9);
    }
}

#[cfg(test)]
#[path = "mleader_edit_prompt_units_tests.rs"]
mod mleader_edit_prompt_units_tests;
