// TRANSFORM — move objects by a plan transformation fitted to any number of
// source/destination point pairs (Helmert or affine, least squares), as used
// to bring a survey or a scanned plan onto another coordinate system.
//
// Workflow:
//   1. Select objects
//   2. Source point → destination point, repeated; Enter ends the pairs
//   3. Helmert (move, rotate, one scale) or Affine (a scale per axis, shear)
//   4. The fit and its residuals are listed; Enter applies it

use document::Handle;
use glam::DVec3;

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityTransform};
use crate::scene::model::wire_model::WireModel;

#[derive(PartialEq)]
enum Step {
    Gathering,
    Source,
    Destination,
    Kind,
    Apply,
}

pub struct FitTransformCommand {
    step: Step,
    handles: Vec<Handle>,
    sources: Vec<DVec3>,
    targets: Vec<DVec3>,
    matrix: Option<[[f64; 4]; 4]>,
}

impl FitTransformCommand {
    pub fn with_selection(handles: Vec<Handle>) -> Self {
        let step = if handles.is_empty() { Step::Gathering } else { Step::Source };
        Self { step, handles, sources: Vec::new(), targets: Vec::new(), matrix: None }
    }

    /// Fit, list the result and wait for Apply; a fit that cannot be made
    /// says why and asks for the kind again.
    fn fit(&mut self, affine: bool) -> CmdResult {
        let plan = |points: &[DVec3]| points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>();
        let Some((m, residuals)) =
            ocs_geom::space::alignment::fit_point_pairs_2d(&plan(&self.sources), &plan(&self.targets), affine)
        else {
            return CmdResult::ReportError(if affine {
                "TRANSFORM  Affine needs three pairs or more, not all in a line.".into()
            } else {
                "TRANSFORM  Helmert needs two pairs or more with distinct source points.".into()
            });
        };
        let lengths: Vec<f64> = residuals.iter().map(|r| r[0].hypot(r[1])).collect();
        let rms = (lengths.iter().map(|l| l * l).sum::<f64>() / lengths.len() as f64).sqrt();
        let (worst, max) = lengths
            .iter()
            .copied()
            .enumerate()
            .fold((0, 0.0), |best, (i, l)| if l > best.1 { (i, l) } else { best });
        let shape = if affine {
            format!(
                "scale X {:.6}, scale Y {:.6}",
                m[0][0].hypot(m[1][0]),
                m[0][1].hypot(m[1][1])
            )
        } else {
            format!(
                "scale {:.6}, rotation {:.6}°",
                m[0][0].hypot(m[1][0]),
                m[1][0].atan2(m[0][0]).to_degrees()
            )
        };
        let mut lines = vec![format!(
            "TRANSFORM  {} from {} pairs: {shape}, move {:.4},{:.4}; RMS {:.4}, largest {:.4} at pair {}",
            if affine { "Affine" } else { "Helmert" },
            lengths.len(),
            m[0][3],
            m[1][3],
            rms,
            max,
            worst + 1
        )];
        lines.extend(
            residuals
                .iter()
                .enumerate()
                .map(|(i, r)| format!("  pair {}: dX {:.4}  dY {:.4}", i + 1, r[0], r[1])),
        );
        self.matrix = Some(m);
        self.step = Step::Apply;
        CmdResult::ReportMessage(lines.join("\n"))
    }
}

impl CadCommand for FitTransformCommand {
    fn name(&self) -> &'static str {
        "TRANSFORM"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Gathering => "TRANSFORM  Select objects:".into(),
            Step::Source if self.sources.len() < 2 => {
                format!("TRANSFORM  Specify source point {}:", self.sources.len() + 1)
            }
            Step::Source => format!(
                "TRANSFORM  Specify source point {} or <done>:",
                self.sources.len() + 1
            ),
            Step::Destination => {
                format!("TRANSFORM  Specify destination point {}:", self.sources.len())
            }
            Step::Kind => "TRANSFORM  Transformation [Helmert / Affine] <Helmert>:".into(),
            Step::Apply => "TRANSFORM  Apply the transformation? [Yes / No] <Yes>:".into(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Kind => vec![CmdOption::new("Helmert", "H"), CmdOption::new("Affine", "A")],
            Step::Apply => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
            _ => vec![],
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if !pt.is_finite() {
            return CmdResult::NeedPoint;
        }
        match self.step {
            Step::Source => {
                self.sources.push(pt);
                self.step = Step::Destination;
            }
            Step::Destination => {
                self.targets.push(pt);
                self.step = Step::Source;
            }
            _ => {}
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Gathering if !self.handles.is_empty() => {
                self.step = Step::Source;
                CmdResult::NeedPoint
            }
            Step::Source if self.sources.len() >= 2 => {
                self.step = Step::Kind;
                CmdResult::NeedPoint
            }
            Step::Source | Step::Destination => CmdResult::NeedPoint,
            Step::Kind => self.fit(false),
            Step::Apply => match self.matrix {
                Some(m) => CmdResult::Edit(DocumentEdit::TransformSelected(
                    self.handles.clone(),
                    EntityTransform::Affine(document::types::Transform::from_matrix(
                        document::types::Matrix4 { m },
                    )),
                )),
                None => CmdResult::Cancel,
            },
            Step::Gathering => CmdResult::Cancel,
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Kind | Step::Apply)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().to_ascii_lowercase();
        match self.step {
            Step::Kind if "helmert".starts_with(&word) && !word.is_empty() => Some(self.fit(false)),
            Step::Kind if "affine".starts_with(&word) && !word.is_empty() => Some(self.fit(true)),
            Step::Apply if "yes".starts_with(&word) && !word.is_empty() => Some(self.on_enter()),
            Step::Apply if "no".starts_with(&word) && !word.is_empty() => Some(CmdResult::Cancel),
            Step::Kind | Step::Apply => Some(CmdResult::NeedPoint),
            _ => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let line = |a: DVec3, b: DVec3, name: String| {
            WireModel::solid(
                name,
                vec![[a.x as f32, a.y as f32, a.z as f32], [b.x as f32, b.y as f32, b.z as f32]],
                WireModel::CYAN,
                false,
            )
        };
        let mut out: Vec<WireModel> = self
            .sources
            .iter()
            .zip(&self.targets)
            .enumerate()
            .map(|(i, (s, t))| line(*s, *t, format!("transform_pair_{i}")))
            .collect();
        if self.step == Step::Destination {
            if let Some(s) = self.sources.last() {
                out.push(line(*s, pt, "transform_pair_preview".into()));
            }
        }
        out
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for FitTransformCommand {
    fn is_selection_gathering(&self) -> bool {
        self.step == Step::Gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["TRANSFORM"] }); // FitTransformCommand
