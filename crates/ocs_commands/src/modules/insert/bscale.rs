//! BSCALE: set or multiply the X, Y and Z scale of block references about
//! their insertion points.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Mode,
    Uniform,
    X,
    Y,
    Z,
}

/// The scaling type and the factors of the selected references.
pub struct BScaleCommand {
    handles: Vec<Handle>,
    step: Step,
    relative: bool,
    x: f64,
    y: f64,
}

impl BScaleCommand {
    pub fn new(handles: Vec<Handle>) -> Self {
        Self {
            handles,
            step: Step::Mode,
            relative: false,
            x: 1.0,
            y: 1.0,
        }
    }

    fn finish(&self, z: f64) -> CmdResult {
        let handles: Vec<String> = self
            .handles
            .iter()
            .map(|h| format!("{:X}", h.value()))
            .collect();
        CmdResult::Dispatch(format!(
            "_BSCALEAPPLY {} {} {} {} {}",
            if self.relative { "R" } else { "A" },
            self.x,
            self.y,
            z,
            handles.join(",")
        ))
    }

    /// Store a factor for the current step and move on.
    fn take(&mut self, v: f64) -> CmdResult {
        match self.step {
            Step::Uniform => {
                self.x = v;
                self.y = v;
                self.finish(v)
            }
            Step::X => {
                self.x = v;
                self.step = Step::Y;
                CmdResult::NeedPoint
            }
            Step::Y => {
                self.y = v;
                self.step = Step::Z;
                CmdResult::NeedPoint
            }
            Step::Z => self.finish(v),
            Step::Mode => CmdResult::NeedPoint,
        }
    }

    fn mode(&self) -> &'static str {
        if self.relative {
            "relative"
        } else {
            "absolute"
        }
    }
}

impl CadCommand for BScaleCommand {
    fn name(&self) -> &'static str {
        "BSCALE"
    }

    fn prompt(&self) -> String {
        let mode = self.mode();
        match self.step {
            Step::Mode => crate::tr!("bscale", "mode"),
            Step::Uniform => crate::tr!("bscale", "uniform", mode = mode),
            Step::X => crate::tr!("bscale", "x", mode = mode),
            Step::Y => crate::tr!("bscale", "y", mode = mode),
            Step::Z => crate::tr!("bscale", "z", mode = mode),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Mode => vec![
                CmdOption::new("Absolute", "A"),
                CmdOption::new("Relative", "R"),
            ],
            Step::Uniform => vec![CmdOption::new("XYZ", "XYZ")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Mode => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches(['_', '.']).to_ascii_uppercase();
        if word.is_empty() {
            return Some(self.on_enter());
        }
        if self.step == Step::Mode {
            return Some(if "ABSOLUTE".starts_with(&word) {
                self.relative = false;
                self.step = Step::Uniform;
                CmdResult::NeedPoint
            } else if "RELATIVE".starts_with(&word) {
                self.relative = true;
                self.step = Step::Uniform;
                CmdResult::NeedPoint
            } else {
                CmdResult::ReportError(crate::tr!("bscale", "invalid-keyword"))
            });
        }
        if self.step == Step::Uniform && word == "XYZ" {
            self.step = Step::X;
            return Some(CmdResult::NeedPoint);
        }
        let value = crate::entities::entry::parse_entry(
            text.trim(),
            crate::entities::entry::EntryKind::Scalar,
        )
        .ok()
        .filter(|v: &f64| v.is_finite());
        Some(match value {
            Some(v) if v != 0.0 => self.take(v),
            Some(_) => CmdResult::ReportError(crate::tr!("bscale", "nonzero")),
            None => CmdResult::ReportError(crate::tr!("bscale", "number")),
        })
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Mode => {
                self.step = Step::Uniform;
                CmdResult::NeedPoint
            }
            Step::Uniform | Step::X => self.take(1.0),
            // <use X scale>
            Step::Y | Step::Z => self.take(self.x),
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for BScaleCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        match self.step {
            Step::Mode => crate::command::DynField::Point,
            _ => crate::command::DynField::Scalar,
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step != Step::Mode
    }
}

/// The scale a reference ends up with: `value` itself (keeping a mirrored
/// axis mirrored) or `value` times the current scale.
pub fn new_scale(current: f64, value: f64, relative: bool) -> f64 {
    if relative {
        current * value
    } else if current < 0.0 {
        -value.abs()
    } else {
        value
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["BSCALE"]
});
