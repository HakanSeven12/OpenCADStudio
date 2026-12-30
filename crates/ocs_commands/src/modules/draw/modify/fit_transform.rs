// TRANSFORM — move objects by a plan transformation fitted to any number of
// source/destination point pairs (Helmert or affine, least squares), as used
// to bring a survey or a scanned plan onto another coordinate system.
//
// Workflow:
//   1. Select objects
//   2. Source point → destination point, repeated; Enter ends the pairs
//   3. Helmert (move, rotate, one scale) or Affine (a scale per axis, shear)
//   4. The fit and its residuals are listed; Enter applies it. Exclude
//      leaves pairs out of the fit, Scale turns Helmert's scale off, Copy
//      applies it to copies.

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
    Exclude,
}

pub struct FitTransformCommand {
    step: Step,
    handles: Vec<Handle>,
    sources: Vec<DVec3>,
    targets: Vec<DVec3>,
    /// Pairs left out of the fit (Exclude); their residuals are still listed.
    excluded: Vec<bool>,
    affine: bool,
    /// Helmert keeps its fitted scale; off fits move and rotation only.
    keep_scale: bool,
    /// Apply to copies, leaving the selected objects where they are.
    copy: bool,
    matrix: Option<[[f64; 4]; 4]>,
}

impl FitTransformCommand {
    pub fn with_selection(handles: Vec<Handle>) -> Self {
        let step = if handles.is_empty() { Step::Gathering } else { Step::Source };
        Self {
            step,
            handles,
            sources: Vec::new(),
            targets: Vec::new(),
            excluded: Vec::new(),
            affine: false,
            keep_scale: true,
            copy: false,
            matrix: None,
        }
    }

    /// Fit the pairs not excluded, list the result and wait for Apply; a fit
    /// that cannot be made says why and leaves the step as it is.
    fn fit(&mut self) -> CmdResult {
        let affine = self.affine;
        let plan = |p: &DVec3| [p.x, p.y];
        let used: Vec<usize> = (0..self.sources.len()).filter(|&i| !self.excluded[i]).collect();
        let source: Vec<[f64; 2]> = used.iter().map(|&i| plan(&self.sources[i])).collect();
        let target: Vec<[f64; 2]> = used.iter().map(|&i| plan(&self.targets[i])).collect();
        let Some((mut m, _)) = ocs_geom::space::alignment::fit_point_pairs_2d(&source, &target, affine)
        else {
            return CmdResult::ReportError(if affine {
                "TRANSFORM  Affine needs three pairs or more, not all in a line.".into()
            } else {
                "TRANSFORM  Helmert needs two pairs or more with distinct source points.".into()
            });
        };
        if !affine && !self.keep_scale {
            // Same least-squares rotation without its scale; the move then
            // takes the source centroid onto the target one.
            let angle = m[1][0].atan2(m[0][0]);
            let (sin, cos) = angle.sin_cos();
            let n = used.len() as f64;
            let mean = |points: &[[f64; 2]]| {
                let sum = points.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
                [sum[0] / n, sum[1] / n]
            };
            let (cs, ct) = (mean(&source), mean(&target));
            m[0][0] = cos;
            m[0][1] = -sin;
            m[1][0] = sin;
            m[1][1] = cos;
            m[0][3] = ct[0] - (cos * cs[0] - sin * cs[1]);
            m[1][3] = ct[1] - (sin * cs[0] + cos * cs[1]);
        }
        let residuals: Vec<[f64; 2]> = self
            .sources
            .iter()
            .zip(&self.targets)
            .map(|(s, t)| {
                [
                    t.x - (m[0][0] * s.x + m[0][1] * s.y + m[0][3]),
                    t.y - (m[1][0] * s.x + m[1][1] * s.y + m[1][3]),
                ]
            })
            .collect();
        let lengths: Vec<f64> = residuals.iter().map(|r| r[0].hypot(r[1])).collect();
        let rms = (used.iter().map(|&i| lengths[i] * lengths[i]).sum::<f64>() / used.len() as f64).sqrt();
        let (worst, max) = used
            .iter()
            .map(|&i| (i, lengths[i]))
            .fold((0, 0.0), |best, (i, l)| if l > best.1 { (i, l) } else { best });
        let shape = if affine {
            format!(
                "scale X {:.6}, scale Y {:.6}",
                m[0][0].hypot(m[1][0]),
                m[0][1].hypot(m[1][1])
            )
        } else {
            format!(
                "scale {:.6}{}, rotation {:.6}°",
                m[0][0].hypot(m[1][0]),
                if self.keep_scale { "" } else { " (kept at 1)" },
                m[1][0].atan2(m[0][0]).to_degrees()
            )
        };
        let mut lines = vec![format!(
            "TRANSFORM  {} from {} pairs: {shape}, move {:.4},{:.4}; RMS {:.4}, largest {:.4} at pair {}",
            if affine { "Affine" } else { "Helmert" },
            used.len(),
            m[0][3],
            m[1][3],
            rms,
            max,
            worst + 1
        )];
        lines.extend(residuals.iter().enumerate().map(|(i, r)| {
            format!(
                "  pair {}: dX {:.4}  dY {:.4}{}",
                i + 1,
                r[0],
                r[1],
                if self.excluded[i] { "  (excluded)" } else { "" }
            )
        }));
        self.matrix = Some(m);
        self.step = Step::Apply;
        CmdResult::ReportMessage(lines.join("\n"))
    }

    /// Exclude (or include again) the pairs numbered in `text` and fit again;
    /// a change that leaves too few pairs is undone.
    fn toggle_pairs(&mut self, text: &str) -> CmdResult {
        let numbers: Option<Vec<usize>> = text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|word| !word.is_empty())
            .map(|word| word.parse::<usize>().ok().filter(|n| (1..=self.sources.len()).contains(n)))
            .collect();
        let Some(numbers) = numbers.filter(|numbers| !numbers.is_empty()) else {
            return CmdResult::ReportError(format!(
                "TRANSFORM  Enter pair numbers from 1 to {}.",
                self.sources.len()
            ));
        };
        let before = self.excluded.clone();
        for n in numbers {
            self.excluded[n - 1] = !self.excluded[n - 1];
        }
        let result = self.fit();
        if matches!(result, CmdResult::ReportError(_)) {
            self.excluded = before;
            self.step = Step::Apply;
        }
        result
    }

    fn apply(&self) -> CmdResult {
        let Some(m) = self.matrix else {
            return CmdResult::Cancel;
        };
        let transform =
            EntityTransform::Affine(document::types::Transform::from_matrix(document::types::Matrix4 { m }));
        CmdResult::Edit(if self.copy {
            DocumentEdit::CopySelectedAndExit(self.handles.clone(), transform)
        } else {
            DocumentEdit::TransformSelected(self.handles.clone(), transform)
        })
    }
}

impl CadCommand for FitTransformCommand {
    fn name(&self) -> &'static str {
        "TRANSFORM"
    }

    fn prompt(&self) -> String {
        let on_off = |on: bool| if on { "on" } else { "off" };
        match self.step {
            Step::Gathering => "TRANSFORM  Select objects:".into(),
            Step::Source if self.sources.len() < 2 => {
                crate::tf!("TRANSFORM  Specify source point {}:", self.sources.len() + 1).into_owned()
            }
            Step::Source => crate::tf!(
                "TRANSFORM  Specify source point {} or <done>:",
                self.sources.len() + 1
            ).into_owned(),
            Step::Destination => {
                crate::tf!("TRANSFORM  Specify destination point {}:", self.sources.len()).into_owned()
            }
            Step::Kind => "TRANSFORM  Transformation [Helmert / Affine] <Helmert>:".into(),
            Step::Apply if self.affine => format!(
                "TRANSFORM  Apply the transformation? [Yes / No / Exclude / Copy ({})] <Yes>:",
                on_off(self.copy)
            ),
            Step::Apply => format!(
                "TRANSFORM  Apply the transformation? [Yes / No / Exclude / Scale ({}) / Copy ({})] <Yes>:",
                on_off(self.keep_scale),
                on_off(self.copy)
            ),
            Step::Exclude => "TRANSFORM  Pair numbers to exclude or include again:".into(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Kind => vec![CmdOption::new("Helmert", "H"), CmdOption::new("Affine", "A")],
            Step::Apply => {
                let mut options = vec![
                    CmdOption::new("Yes", "Y"),
                    CmdOption::new("No", "N"),
                    CmdOption::new("Exclude", "E"),
                ];
                if !self.affine {
                    options.push(CmdOption::new("Scale", "S"));
                }
                options.push(CmdOption::new("Copy", "C"));
                options
            }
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
                self.excluded.push(false);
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
            Step::Source => CmdResult::ReportError(
                "TRANSFORM  Helmert needs two pairs or more with distinct source points.".into(),
            ),
            Step::Destination => CmdResult::ReportError(format!(
                "TRANSFORM  Pair {} still needs its destination point.",
                self.sources.len()
            )),
            Step::Kind => {
                self.affine = false;
                self.fit()
            }
            Step::Apply => self.apply(),
            Step::Exclude => {
                self.step = Step::Apply;
                CmdResult::NeedPoint
            }
            Step::Gathering => CmdResult::Cancel,
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Kind | Step::Apply | Step::Exclude)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().to_ascii_lowercase();
        let is = |option: &str| !word.is_empty() && option.starts_with(&word);
        match self.step {
            Step::Kind if is("helmert") => {
                self.affine = false;
                Some(self.fit())
            }
            Step::Kind if is("affine") => {
                self.affine = true;
                Some(self.fit())
            }
            Step::Apply if is("yes") => Some(self.apply()),
            Step::Apply if is("no") => Some(CmdResult::Cancel),
            Step::Apply if is("exclude") => {
                self.step = Step::Exclude;
                Some(CmdResult::NeedPoint)
            }
            Step::Apply if !self.affine && is("scale") => {
                self.keep_scale = !self.keep_scale;
                Some(self.fit())
            }
            Step::Apply if is("copy") => {
                self.copy = !self.copy;
                Some(CmdResult::NeedPoint)
            }
            Step::Exclude if !word.is_empty() => Some(self.toggle_pairs(&word)),
            Step::Kind | Step::Apply | Step::Exclude => Some(CmdResult::NeedPoint),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_with_too_few_pairs_says_what_is_missing() {
        let mut command = FitTransformCommand::with_selection(vec![Handle::new(1)]);
        let said = |result| match result {
            CmdResult::ReportError(text) => text,
            _ => String::new(),
        };
        assert!(said(command.on_enter()).contains("two pairs"));
        command.on_point(DVec3::ZERO);
        assert!(said(command.on_enter()).contains("Pair 1"));
        command.on_point(DVec3::X);
        assert!(said(command.on_enter()).contains("two pairs"));
        // The command goes on with the second pair.
        command.on_point(DVec3::Y);
        command.on_point(DVec3::new(1.0, 1.0, 0.0));
        assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
        assert!(command.prompt().contains("Helmert"));
    }
}
