// Copy tool — ribbon definition + interactive command.
//
// Command:  COPY (CO)
//   Requires at least one entity selected before starting.
//   Step 1: pick base point
//   Step 2+: each click makes another copy at (click - base); Enter to finish.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, EntityTransform};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

// ── Ribbon definition ──────────────────────────────────────────────────────

pub fn tool() -> ToolDef {
    ToolDef {
        id: "COPY",
        label: "Copy",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/copy.svg")),
        event: ModuleEvent::Command("COPY".to_string()),
    }
}

// ── Command implementation ─────────────────────────────────────────────────

enum Step {
    Base,
    Placing(DVec3),
    /// Displacement option: the next point / typed coordinate is the vector.
    Displacement,
}

pub struct CopyCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: Step,
    count: usize,
    /// Number of items for an Array copy (None = place copies one at a time).
    array_count: Option<usize>,
    /// Array Fit: the picked point is the last item, not the second.
    array_fit: bool,
    /// True while the next typed value is captured as the array item count.
    awaiting_count: bool,
    /// mEasure: one copy every this distance from the base towards the
    /// picked point, as many as fit.
    measure: Option<f64>,
    /// True while the next typed value is captured as the mEasure distance.
    awaiting_distance: bool,
    /// dIvide: this many copies spread evenly up to the picked point.
    divide: Option<usize>,
    /// True while the next typed value is captured as the dIvide count.
    awaiting_divide: bool,
    /// True while the mOde prompt (Single / Multiple) is up.
    awaiting_mode: bool,
    /// COPYMODE: Single ends the command after the first copy.
    single: bool,
    /// COPYTOLAYER already created these handles in its single undo snapshot.
    moving_layer_copies: bool,
}

impl CopyCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            handles,
            wire_models,
            step: Step::Base,
            count: 0,
            array_count: None,
            array_fit: false,
            awaiting_count: false,
            measure: None,
            awaiting_distance: false,
            divide: None,
            awaiting_divide: false,
            awaiting_mode: false,
            single: false,
            moving_layer_copies: false,
        }
    }

    pub fn move_layer_copies(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        let mut cmd = Self::new(handles, wire_models);
        cmd.moving_layer_copies = true;
        cmd
    }
}

impl CopyCommand {
    /// Where an Array puts its copies for a pick `delta` from the base: one
    /// step of `delta` apart, or with Fit spread so the last lands on it.
    fn array_offsets(&self, delta: DVec3) -> Vec<DVec3> {
        let n = self.array_count.unwrap_or(2).max(2);
        let step = if self.array_fit {
            delta / (n - 1) as f64
        } else {
            delta
        };
        (1..n).map(|k| step * k as f64).collect()
    }

    /// True once Array, mEasure or dIvide chose how the copies are spread:
    /// the next pick places them all and ends the command.
    fn spreads(&self) -> bool {
        self.array_count.is_some() || self.measure.is_some() || self.divide.is_some()
    }

    /// Where the spread puts its copies for a pick `delta` from the base;
    /// `None` when mEasure would place more copies than an array may hold.
    fn spread_offsets(&self, delta: DVec3) -> Option<Vec<DVec3>> {
        if let Some(distance) = self.measure {
            return measure_offsets(delta, distance);
        }
        if let Some(n) = self.divide {
            return Some((1..=n).map(|k| delta * (k as f64 / n as f64)).collect());
        }
        Some(self.array_offsets(delta))
    }
}

/// mEasure: copies every `distance` along `delta`, as many as fit in its
/// length (the last may stop short of the picked point). `None` when that
/// is more copies than an array may hold.
fn measure_offsets(delta: DVec3, distance: f64) -> Option<Vec<DVec3>> {
    let length = delta.length();
    if !(distance > 0.0) || length < f64::EPSILON {
        return Some(Vec::new());
    }
    // Tolerate the rounding of a point picked exactly on a multiple.
    let count = (length / distance + 1e-9).floor();
    if !super::array::array_items_within_limit(&[count as u64 + 1]) {
        return None;
    }
    let step = delta / length * distance;
    Some((1..=count as usize).map(|k| step * k as f64).collect())
}

impl CadCommand for CopyCommand {
    fn name(&self) -> &'static str {
        if self.moving_layer_copies {
            "COPYTOLAYER"
        } else {
            "COPY"
        }
    }

    fn prompt(&self) -> String {
        if self.moving_layer_copies {
            return match self.step {
                Step::Base => {
                    crate::t!("Specify base point or [Displacement/eXit] <eXit>:").into_owned()
                }
                Step::Placing(_) => crate::t!(
                    "Specify second point of displacement or <use first point as displacement>:"
                )
                .into_owned(),
                Step::Displacement => {
                    let zero = crate::entities::prompt_values::length(0.0);
                    crate::tf!("Specify displacement <{},{},{}>:", zero, zero, zero).into_owned()
                }
            };
        }
        if self.awaiting_count {
            return crate::tr!("command-copy", "array-count");
        }
        if self.awaiting_distance {
            return crate::tr!("command-copy", "measure-distance");
        }
        if self.awaiting_divide {
            return crate::tr!("command-copy", "divide-count");
        }
        if self.awaiting_mode {
            return crate::tr!("command-copy", "mode");
        }
        match &self.step {
            Step::Base => crate::tr!("command-copy", "base", count = (self.handles.len() as i64),),
            Step::Placing(base) => {
                if let Some(distance) = self.measure {
                    crate::tr!(
                        "command-copy",
                        "measure-target",
                        distance = crate::entities::prompt_values::length(distance),
                        x = crate::entities::prompt_values::length(base.x),
                        y = crate::entities::prompt_values::length(base.y),
                    )
                } else if let Some(n) = self.divide {
                    crate::tr!(
                        "command-copy",
                        "divide-target",
                        count = (n as i64),
                        x = crate::entities::prompt_values::length(base.x),
                        y = crate::entities::prompt_values::length(base.y),
                    )
                } else if let Some(n) = self.array_count {
                    crate::tr!(
                        "command-copy",
                        "array-target",
                        count = (n as i64),
                        x = crate::entities::prompt_values::length(base.x),
                        y = crate::entities::prompt_values::length(base.y),
                    )
                } else {
                    crate::tr!(
                        "command-copy",
                        "target",
                        count = (self.count as i64),
                        x = crate::entities::prompt_values::length(base.x),
                        y = crate::entities::prompt_values::length(base.y),
                    )
                }
            }
            Step::Displacement => crate::tr!("command-copy", "displacement"),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        if self.moving_layer_copies {
            return match self.step {
                Step::Base => vec![
                    CmdOption::new("Displacement", "D"),
                    CmdOption::new("eXit", "X"),
                ],
                _ => Vec::new(),
            };
        }
        if self.awaiting_count || self.awaiting_distance || self.awaiting_divide {
            return Vec::new();
        }
        if self.awaiting_mode {
            return vec![
                CmdOption::new("Single", "S"),
                CmdOption::new("Multiple", "M"),
            ];
        }
        match self.step {
            Step::Base => vec![
                CmdOption::new("Displacement", "D"),
                CmdOption::new("mOde", "O"),
            ],
            Step::Placing(_) if self.array_count.is_some() => {
                if self.array_fit {
                    Vec::new()
                } else {
                    vec![CmdOption::new("Fit", "F")]
                }
            }
            Step::Placing(_) if self.spreads() => Vec::new(),
            Step::Placing(_) => {
                let mut opts = vec![
                    CmdOption::new("Array", "A"),
                    CmdOption::new("mEasure", "E"),
                    CmdOption::new("dIvide", "I"),
                ];
                if self.count > 0 {
                    opts.push(CmdOption::new("Undo", "U"));
                }
                opts.push(CmdOption::enter("Exit"));
                opts
            }
            Step::Displacement => Vec::new(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.moving_layer_copies {
            let delta = match self.step {
                Step::Base => {
                    self.step = Step::Placing(pt);
                    return CmdResult::NeedPoint;
                }
                Step::Placing(base) => pt - base,
                Step::Displacement => pt,
            };
            return CmdResult::Edit(DocumentEdit::MoveLayerCopies(self.handles.clone(), delta));
        }
        match &self.step {
            Step::Base => {
                self.step = Step::Placing(pt);
                CmdResult::Request(HostRequest::CopyToClipboard {
                    handles: self.handles.clone(),
                    base: pt,
                })
            }
            Step::Placing(base) => {
                let delta = pt - *base;
                if self.spreads() {
                    // Array / mEasure / dIvide: place every copy at once
                    // (Array: n-1 copies at delta, 2·delta, … so the result
                    // is n evenly spaced items including the original). Ends here.
                    let Some(offsets) = self.spread_offsets(delta) else {
                        return super::array::array_limit_error();
                    };
                    if offsets.is_empty() {
                        // mEasure: the point is closer than one distance.
                        return CmdResult::NeedPoint;
                    }
                    let transforms: Vec<EntityTransform> =
                        offsets.into_iter().map(EntityTransform::Translate).collect();
                    CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), transforms))
                } else if self.single {
                    // Single mode: one copy, then done.
                    CmdResult::Edit(DocumentEdit::BatchCopy(
                        self.handles.clone(),
                        vec![EntityTransform::Translate(delta)],
                    ))
                } else {
                    self.count += 1;
                    CmdResult::Edit(DocumentEdit::CopySelected(self.handles.clone(), EntityTransform::Translate(delta)))
                }
            }
            // The point (typically typed as `dx,dy`) is the displacement itself.
            Step::Displacement => {
                CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), vec![EntityTransform::Translate(pt)]))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.moving_layer_copies {
            return match self.step {
                Step::Base => CmdResult::Cancel,
                Step::Placing(base) => CmdResult::Edit(DocumentEdit::MoveLayerCopies(self.handles.clone(), base)),
                Step::Displacement => CmdResult::Edit(DocumentEdit::MoveLayerCopies(self.handles.clone(), DVec3::ZERO)),
            };
        }
        // Cancel an in-progress Array count / mEasure distance / dIvide
        // count / mode entry; otherwise finish.
        if self.awaiting_count || self.awaiting_distance || self.awaiting_divide {
            self.awaiting_count = false;
            self.awaiting_distance = false;
            self.awaiting_divide = false;
            return CmdResult::NeedPoint;
        }
        if self.awaiting_mode {
            self.awaiting_mode = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Placing(_) | Step::Base)
    }

    fn point_step_accepts_keywords(&self) -> bool {
        // Keywords ride along with the point picks, but a typed item count
        // or mode answer goes straight through on_text_input.
        matches!(self.step, Step::Placing(_) | Step::Base)
            && !self.awaiting_count
            && !self.awaiting_distance
            && !self.awaiting_divide
            && !self.awaiting_mode
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.moving_layer_copies {
            return match (&self.step, text.trim().to_uppercase().as_str()) {
                (Step::Base, "D" | "DISPLACEMENT") => {
                    self.step = Step::Displacement;
                    Some(CmdResult::NeedPoint)
                }
                (Step::Base, "X" | "EXIT") => Some(CmdResult::Cancel),
                _ => None,
            };
        }
        if self.awaiting_count {
            // Enter leaves the array option; a word keeps its prompt open.
            if !text.trim().is_empty() {
                let Some(n) = array_count(text).filter(|n| *n >= 2) else {
                    return Some(super::array::count_error());
                };
                if !super::array::array_items_within_limit(&[n as u64]) {
                    return Some(super::array::array_limit_error());
                }
                self.array_count = Some(n);
            }
            self.awaiting_count = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.awaiting_distance {
            // A decimal comma reads as a point: one number is asked for.
            if !text.trim().is_empty() {
                match crate::entities::common::parse_typed_length(text) {
                    Some(distance) if distance > 0.0 => self.measure = Some(distance),
                    _ => {
                        return Some(CmdResult::ReportError(
                            crate::t!("Requires a positive number.").into_owned(),
                        ))
                    }
                }
            }
            self.awaiting_distance = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.awaiting_divide {
            if !text.trim().is_empty() {
                let Some(n) = array_count(text).filter(|n| *n >= 1) else {
                    return Some(super::array::count_error());
                };
                if !super::array::array_items_within_limit(&[(n as u64).saturating_add(1)]) {
                    return Some(super::array::array_limit_error());
                }
                self.divide = Some(n);
            }
            self.awaiting_divide = false;
            return Some(CmdResult::NeedPoint);
        }
        let upper = text.trim().to_uppercase();
        if self.awaiting_mode {
            match upper.as_str() {
                "S" | "SINGLE" => self.single = true,
                "M" | "MULTIPLE" => self.single = false,
                _ => return Some(CmdResult::NeedPoint),
            }
            self.awaiting_mode = false;
            return Some(CmdResult::NeedPoint);
        }
        match (&self.step, upper.as_str()) {
            (Step::Base, "D" | "DISPLACEMENT") => {
                self.step = Step::Displacement;
                Some(CmdResult::NeedPoint)
            }
            (Step::Base, "O" | "MODE") => {
                self.awaiting_mode = true;
                Some(CmdResult::NeedPoint)
            }
            (Step::Placing(_), "F" | "FIT") if self.array_count.is_some() => {
                self.array_fit = true;
                Some(CmdResult::NeedPoint)
            }
            (Step::Placing(_), "A" | "ARRAY") => {
                self.awaiting_count = true;
                Some(CmdResult::NeedPoint)
            }
            (Step::Placing(_), "E" | "MEASURE") if !self.spreads() => {
                self.awaiting_distance = true;
                Some(CmdResult::NeedPoint)
            }
            (Step::Placing(_), "I" | "DIVIDE") if !self.spreads() => {
                self.awaiting_divide = true;
                Some(CmdResult::NeedPoint)
            }
            // Undo: take back the last copy placed by this command.
            (Step::Placing(_), "U" | "UNDO") if self.count > 0 => {
                self.count -= 1;
                Some(CmdResult::UndoDocument)
            }
            _ => None,
        }
    }

    fn groups_undo(&self) -> bool {
        self.moving_layer_copies
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if matches!(self.step, Step::Placing(_)) && self.count > 0 {
            self.on_text_input("U")
        } else {
            None
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let Step::Placing(base) = &self.step else {
            return vec![];
        };
        let delta = pt - *base;
        // An Array / mEasure / dIvide shows every item it will place along
        // the cursor (none past the array limit).
        let offsets = if self.spreads() {
            self.spread_offsets(delta).unwrap_or_default()
        } else {
            vec![delta]
        };
        let mut out: Vec<WireModel> = offsets
            .iter()
            .flat_map(|offset| {
                self.wire_models
                    .iter()
                    .map(move |w| w.translated(offset.as_vec3()))
            })
            .collect();
        out.push(WireModel::solid(
            "rubber_band".into(),
            vec![
                [base.x as f32, base.y as f32, base.z as f32],
                [pt.x as f32, pt.y as f32, pt.z as f32],
            ],
            WireModel::CYAN,
            false,
        ));
        out
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for CopyCommand {
    fn resolved_anchor(&self) -> Option<DVec3> {
        match self.step {
            Step::Placing(base) => Some(base),
            _ => None,
        }
    }
    fn takes_displacement(&self) -> bool {
        matches!(self.step, Step::Displacement)
    }
    fn first_point_as_displacement(&self) -> Option<DVec3> {
        match self.step {
            Step::Placing(base) if self.moving_layer_copies => Some(base),
            _ => None,
        }
    }
}

impl crate::command::PreviewExtras for CopyCommand {
    fn preview_hidden_handles(&self) -> &[Handle] {
        if self.moving_layer_copies && matches!(self.step, Step::Placing(_)) {
            &self.handles
        } else {
            &[]
        }
    }
}

/// A typed array count: a whole number, not negative. A count too large to
/// read is past the item limit, so it reads as the largest count and the
/// limit check refuses it with its message.
fn array_count(text: &str) -> Option<usize> {
    use crate::entities::entry::{parse_entry, EntryError, EntryKind};
    match parse_entry(text, EntryKind::Count) {
        Ok(n) if n >= 0.0 => Some(n as usize),
        Err(EntryError::OutOfRange) => Some(usize::MAX),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keywords(cmd: &CopyCommand) -> Vec<String> {
        cmd.options().into_iter().map(|o| o.keyword).collect()
    }

    #[test]
    fn array_preview_shows_every_item_and_fit_spreads_them_to_the_point() {
        let square = WireModel::solid(
            "sq".into(),
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::CYAN,
            false,
        );
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![square]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("A");
        let _ = cmd.on_text_input("4");
        let starts = |cmd: &mut CopyCommand, pt: DVec3| -> Vec<f32> {
            cmd.on_preview_wires(pt)
                .iter()
                .filter(|w| w.name == "preview_sq")
                .map(|w| w.points[0][0])
                .collect()
        };
        assert_eq!(
            starts(&mut cmd, DVec3::new(10.0, 0.0, 0.0)),
            vec![10.0, 20.0, 30.0]
        );
        assert!(keywords(&cmd).contains(&"F".to_string()));
        let _ = cmd.on_text_input("F");
        assert_eq!(
            starts(&mut cmd, DVec3::new(30.0, 0.0, 0.0)),
            vec![10.0, 20.0, 30.0]
        );
        match cmd.on_point(DVec3::new(30.0, 0.0, 0.0)) {
            CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) => {
                let xs: Vec<f64> = transforms
                    .iter()
                    .map(|t| match t {
                        EntityTransform::Translate(d) => d.x,
                        _ => panic!("translate"),
                    })
                    .collect();
                assert_eq!(
                    xs,
                    vec![10.0, 20.0, 30.0],
                    "Fit: the last copy on the picked point"
                );
            }
            _ => panic!("the array places its copies"),
        }
    }

    /// A word at "Enter number of items" left the array option without a
    /// line, and the next click made one copy.
    #[test]
    fn an_unreadable_count_keeps_its_prompt() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        cmd.awaiting_count = true;
        for word in ["R", "1"] {
            assert!(matches!(cmd.on_text_input(word), Some(CmdResult::ReportError(_))), "{word}");
            assert!(cmd.awaiting_count);
        }
        assert!(matches!(cmd.on_text_input("4"), Some(CmdResult::NeedPoint)));
        assert_eq!((cmd.awaiting_count, cmd.array_count), (false, Some(4)));

        cmd.awaiting_distance = true;
        assert!(matches!(cmd.on_text_input("far"), Some(CmdResult::ReportError(_))));
        assert!(cmd.awaiting_distance);
    }

    #[test]
    fn array_count_above_the_item_limit_is_rejected() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        cmd.awaiting_count = true;
        assert!(matches!(
            cmd.on_text_input("18446744073709551615"),
            Some(CmdResult::ReportError(_))
        ));
        assert!(cmd.awaiting_count, "the count prompt stays up");
        assert_eq!(cmd.array_count, None);
    }

    #[test]
    fn mode_single_exits_after_one_copy() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        assert_eq!(keywords(&cmd), ["D", "O"]);
        assert!(matches!(cmd.on_text_input("O"), Some(CmdResult::NeedPoint)));
        assert_eq!(keywords(&cmd), ["S", "M"]);
        assert!(matches!(cmd.on_text_input("S"), Some(CmdResult::NeedPoint)));
        cmd.on_point(DVec3::ZERO);
        match cmd.on_point(DVec3::new(10.0, 0.0, 0.0)) {
            CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) => assert_eq!(transforms.len(), 1),
            _ => panic!("single mode should copy once and end"),
        }
    }

    #[test]
    fn multiple_mode_keeps_copying_and_undo_takes_one_back() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        cmd.on_point(DVec3::ZERO);
        assert_eq!(keywords(&cmd), ["A", "E", "I", ""], "no Undo before a copy is placed");
        assert!(matches!(
            cmd.on_point(DVec3::new(10.0, 0.0, 0.0)),
            CmdResult::Edit(DocumentEdit::CopySelected(..))
        ));
        assert_eq!(keywords(&cmd), ["A", "E", "I", "U", ""]);
        assert!(matches!(
            cmd.on_text_input("U"),
            Some(CmdResult::UndoDocument)
        ));
        assert_eq!(keywords(&cmd), ["A", "E", "I", ""]);
        assert!(cmd.on_text_input("U").is_none(), "nothing left to undo");
    }

    #[test]
    fn displacement_option_copies_by_vector() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        cmd.on_text_input("D");
        match cmd.on_point(DVec3::new(1.0, 2.0, 0.0)) {
            CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) => {
                assert!(
                    matches!(transforms[0], EntityTransform::Translate(d) if d == DVec3::new(1.0, 2.0, 0.0))
                );
            }
            _ => panic!("expected one copy by the displacement"),
        }
    }

    fn placed_xs(result: CmdResult) -> Vec<f64> {
        match result {
            CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) => transforms
                .iter()
                .map(|t| match t {
                    EntityTransform::Translate(d) => (d.x * 1e9).round() / 1e9,
                    _ => panic!("translate"),
                })
                .collect(),
            _ => panic!("the copies are placed at once"),
        }
    }

    #[test]
    fn measure_copies_every_distance_as_many_as_fit() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        assert!(matches!(cmd.on_text_input("E"), Some(CmdResult::NeedPoint)));
        assert!(!cmd.point_step_accepts_keywords(), "the distance is typed");
        assert!(keywords(&cmd).is_empty());
        let _ = cmd.on_text_input("2,5");
        assert_eq!(cmd.measure, Some(2.5), "a decimal comma reads as a point");
        assert!(keywords(&cmd).is_empty(), "no other spread once one is chosen");
        assert!(cmd.on_text_input("I").is_none());
        assert_eq!(
            placed_xs(cmd.on_point(DVec3::new(11.0, 0.0, 0.0))),
            vec![2.5, 5.0, 7.5, 10.0],
            "the last copy stops short of the point"
        );
    }

    #[test]
    fn measure_keeps_a_copy_on_a_point_picked_on_a_multiple() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("E");
        let _ = cmd.on_text_input("0.1");
        assert_eq!(placed_xs(cmd.on_point(DVec3::new(0.3, 0.0, 0.0))).len(), 3);
    }

    #[test]
    fn measure_closer_than_one_distance_waits_for_another_point() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("E");
        let _ = cmd.on_text_input("100");
        assert!(matches!(
            cmd.on_point(DVec3::new(10.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
    }

    #[test]
    fn measure_past_the_item_limit_is_rejected() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("E");
        let _ = cmd.on_text_input("0.000001");
        assert!(matches!(
            cmd.on_point(DVec3::new(1000.0, 0.0, 0.0)),
            CmdResult::ReportError(_)
        ));
    }

    #[test]
    fn measure_asks_again_for_a_distance_that_is_not_positive() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("E");
        assert!(matches!(cmd.on_text_input("-5"), Some(CmdResult::ReportError(_))));
        assert_eq!(cmd.measure, None);
        assert!(cmd.awaiting_distance, "still asking");
        let _ = cmd.on_text_input("");
        assert_eq!(keywords(&cmd), ["A", "E", "I", ""], "back to the options");
    }

    #[test]
    fn divide_spreads_the_copies_evenly_to_the_point() {
        let square = WireModel::solid(
            "sq".into(),
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::CYAN,
            false,
        );
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![square]);
        let _ = cmd.on_point(DVec3::ZERO);
        assert!(matches!(cmd.on_text_input("DIVIDE"), Some(CmdResult::NeedPoint)));
        let _ = cmd.on_text_input("4");
        assert_eq!(cmd.divide, Some(4));
        let previews = cmd
            .on_preview_wires(DVec3::new(20.0, 0.0, 0.0))
            .iter()
            .filter(|w| w.name == "preview_sq")
            .count();
        assert_eq!(previews, 4, "the preview shows every copy");
        assert_eq!(
            placed_xs(cmd.on_point(DVec3::new(20.0, 0.0, 0.0))),
            vec![5.0, 10.0, 15.0, 20.0]
        );
    }

    #[test]
    fn enter_backs_out_of_the_distance_and_count_prompts() {
        let mut cmd = CopyCommand::new(vec![Handle::new(1)], vec![]);
        let _ = cmd.on_point(DVec3::ZERO);
        let _ = cmd.on_text_input("I");
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert_eq!(cmd.divide, None);
        assert!(cmd.point_step_accepts_keywords());
        let _ = cmd.on_text_input("E");
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert_eq!(cmd.measure, None);
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// COPY's array reads its counts as whole numbers and its measure as a length.
    #[test]
    fn copy_array_reads_counts_and_a_length() {
        in_units(4, || {
            let mut command = CopyCommand::new(vec![], vec![]);
            command.awaiting_count = true;
            let _ = command.on_text_input("=2*3");
            assert_eq!(command.array_count, Some(6));
            command.awaiting_distance = true;
            let _ = command.on_text_input("1cm");
            assert_eq!(command.measure, Some(10.0));
            command.awaiting_divide = true;
            let _ = command.on_text_input("=8/2");
            assert_eq!(command.divide, Some(4));
        });
    }
}

#[cfg(test)]
#[path = "copy_prompt_units_tests.rs"]
mod copy_prompt_units_tests;
