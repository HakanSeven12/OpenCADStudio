// Scale tool — ribbon definition + interactive command.
//
// Command:  SCALE (SC)
//   Requires at least one entity selected.
//   Step 1: pick base (scale center)
//   Step 2: specify scale factor — drag for a live preview or type a factor.
//           A picked point gives the cursor distance from the base
//           (SCALEPICKMODE 0, the default), or that distance divided by half
//           the larger side of the selection's extents (SCALEPICKMODE 1), so
//           the selection keeps its size half its size away from the base.
//           A live ghost of the selection tracks the cursor from the first
//           move onward.
//
//   Reference scaling: type `R` at step 2 to define the factor as
//   new-length / reference-length. The reference length may be typed or
//   measured between two points; the new length may be typed or measured
//   from the scale base.

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, DynField, EntityTransform};
use crate::modules::draw::defaults;
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

enum Step {
    Base,
    /// Default flow: factor is the cursor distance from `base` over
    /// [`ScaleCommand::unit`].
    Factor {
        base: DVec3,
    },
    /// Reference flow: waiting for the first of two independent points, or a
    /// typed reference length.
    RefFirst {
        base: DVec3,
    },
    /// Reference flow: measuring the reference length from `first`.
    RefSecond {
        base: DVec3,
        first: DVec3,
    },
    /// Reference flow: factor is `cursor_dist / ref_dist` from `base`.
    RefNew {
        base: DVec3,
        ref_dist: f64,
    },
    /// The Points option: the new length runs from one picked point to
    /// another.
    NewFirst {
        base: DVec3,
        ref_dist: f64,
    },
    NewSecond {
        base: DVec3,
        ref_dist: f64,
        first: DVec3,
    },
}

pub struct ScaleCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: Step,
    default_factor: f64,
    /// Cursor distance from the base that means factor 1: 1 with
    /// SCALEPICKMODE 0; with 1, half the larger side of the selection's
    /// extents (1 when it has no extent).
    unit: f64,
    /// The Copy option: transform a duplicate and leave the source in place.
    copy: bool,
}

impl ScaleCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        let unit = if defaults::get_scale_pick_mode() == 1 {
            drag_unit(&wire_models)
        } else {
            1.0
        };
        Self {
            handles,
            wire_models,
            unit,
            step: Step::Base,
            default_factor: defaults::get_scale_factor(),
            copy: false,
        }
    }

    /// The factor a point at `pt` gives in the default flow.
    fn drag_factor(&self, base: DVec3, pt: DVec3) -> f64 {
        base.distance(pt) / self.unit
    }

    /// Commit a uniform scale about `base` and end the command.
    fn commit(&self, base: DVec3, factor: f64) -> CmdResult {
        defaults::set_scale_factor(factor);
        let transform = EntityTransform::Scale {
            center: base,
            factor,
        };
        if self.copy {
            CmdResult::Edit(DocumentEdit::CopySelectedAndExit(self.handles.clone(), transform))
        } else {
            CmdResult::Edit(DocumentEdit::TransformSelected(self.handles.clone(), transform))
        }
    }
}

impl CadCommand for ScaleCommand {
    fn name(&self) -> &'static str {
        "SCALE"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Base => t!(
                "SCALE  Specify base point  [%{count} objects]:",
                count = self.handles.len()
            )
            .into_owned(),
            Step::Factor { .. } => {
                let f = crate::entities::prompt_values::decimal(self.default_factor);
                t!(
                    "SCALE  Specify scale factor or [Copy/Reference]  <%{f}>:",
                    f = f
                )
                .into_owned()
            }
            Step::RefFirst { .. } => {
                t!("SCALE  Specify first reference point or type reference length:").into_owned()
            }
            Step::RefSecond { .. } => t!("SCALE  Specify second reference point:").into_owned(),
            Step::RefNew { ref_dist, .. } => {
                let d = crate::entities::prompt_values::length(*ref_dist);
                t!(
                    "SCALE  Specify new length from base, type a length or [Points]  [ref=%{d}]:",
                    d = d
                )
                .into_owned()
            }
            Step::NewFirst { .. } => t!("SCALE  Specify first point of the new length:").into_owned(),
            Step::NewSecond { .. } => t!("SCALE  Specify second point of the new length:").into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match &self.step {
            // Copy and reference scaling are offered at the factor step.
            Step::Factor { .. } => vec![
                CmdOption::new(t!("Copy").as_ref(), "C"),
                CmdOption::new(t!("Reference").as_ref(), "R"),
            ],
            Step::RefNew { .. } => vec![CmdOption::new(t!("Points").as_ref(), "P")],
            _ => vec![],
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            Step::Base => {
                self.step = Step::Factor { base: pt };
                CmdResult::NeedPoint
            }
            Step::Factor { base } => {
                let base = *base;
                let factor = self.drag_factor(base, pt);
                if factor <= f64::EPSILON {
                    return CmdResult::NeedPoint;
                }
                self.commit(base, factor)
            }
            Step::RefFirst { base } => {
                let base = *base;
                self.step = Step::RefSecond { base, first: pt };
                CmdResult::NeedPoint
            }
            Step::RefSecond { base, first } => {
                let base = *base;
                let ref_dist = first.distance(pt);
                if ref_dist <= f64::EPSILON {
                    return CmdResult::NeedPoint;
                }
                self.step = Step::RefNew { base, ref_dist };
                CmdResult::NeedPoint
            }
            Step::RefNew { base, ref_dist } => {
                let base = *base;
                let new_dist = base.distance(pt);
                if new_dist <= f64::EPSILON {
                    return CmdResult::NeedPoint;
                }
                self.commit(base, new_dist / *ref_dist)
            }
            Step::NewFirst { base, ref_dist } => {
                self.step = Step::NewSecond { base: *base, ref_dist: *ref_dist, first: pt };
                CmdResult::NeedPoint
            }
            Step::NewSecond { base, ref_dist, first } => {
                let new_dist = first.distance(pt);
                if new_dist <= f64::EPSILON {
                    return CmdResult::NeedPoint;
                }
                self.commit(*base, new_dist / *ref_dist)
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // Enter at the factor step accepts the stored default factor.
        if let Step::Factor { base } = &self.step {
            let base = *base;
            return self.commit(base, self.default_factor);
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        match &self.step {
            Step::Factor { base } => {
                let base = *base;
                // `C` / `Copy` keeps the source and scales a duplicate; the
                // prompt stays at the factor step so the value follows.
                // `R` / `Reference` switches to reference scaling.
                let low = t.to_ascii_lowercase();
                if low == "c" || low == "copy" {
                    self.copy = true;
                    return Some(CmdResult::NeedPoint);
                }
                if low == "r" || low == "reference" {
                    self.step = Step::RefFirst { base };
                    return Some(CmdResult::NeedPoint);
                }
                let factor = crate::entities::entry::parse_entry(
                    t,
                    crate::entities::entry::EntryKind::Scalar,
                )
                .ok()?;
                if factor <= 0.0 {
                    return crate::command::refuse_value("Value must be positive and nonzero.");
                }
                Some(self.commit(base, factor))
            }
            Step::RefFirst { base } => {
                let base = *base;
                let ref_dist = crate::entities::common::parse_typed_length(t)?;
                if ref_dist > 0.0 {
                    self.step = Step::RefNew { base, ref_dist };
                    return Some(CmdResult::NeedPoint);
                }
                crate::command::refuse_value("Value must be positive and nonzero.")
            }
            Step::RefSecond { .. } | Step::NewFirst { .. } | Step::NewSecond { .. } => None,
            Step::RefNew { base, ref_dist } => {
                let (base, ref_dist) = (*base, *ref_dist);
                if t.eq_ignore_ascii_case("p") || t.eq_ignore_ascii_case("points") {
                    self.step = Step::NewFirst { base, ref_dist };
                    return Some(CmdResult::NeedPoint);
                }
                let new_len = crate::entities::common::parse_typed_length(t)?;
                let factor = new_len / ref_dist;
                if !factor.is_finite() || factor <= 0.0 {
                    return crate::command::refuse_value("Value must be positive and nonzero.");
                }
                Some(self.commit(base, factor))
            }
            Step::Base => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let mut from = None;
        let (base, factor): (DVec3, f64) = match &self.step {
            Step::NewSecond { base, ref_dist, first } => {
                from = Some(*first);
                (*base, first.distance(pt) / ref_dist)
            }
            // Default flow: scale live by the same factor a click gives.
            Step::Factor { base } => (*base, self.drag_factor(*base, pt)),
            // Reference flow, new-length step: factor = cursor_dist / ref_dist.
            Step::RefNew { base, ref_dist } => (*base, base.distance(pt) / ref_dist),
            // The reference length is measured between two points independent
            // of the scale base.
            Step::RefSecond { first, .. } => {
                return vec![WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![first.to_array(), pt.to_array()],
                    WireModel::CYAN,
                    false,
                )];
            }
            Step::Base | Step::RefFirst { .. } | Step::NewFirst { .. } => return vec![],
        };
        let mut out: Vec<WireModel> = self
            .wire_models
            .iter()
            .map(|w| w.scaled_precise(base, factor))
            .collect();
        out.push(WireModel::solid_f64(
            "rubber_band".into(),
            vec![from.unwrap_or(base).to_array(), pt.to_array()],
            WireModel::CYAN,
            false,
        ));
        out
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for ScaleCommand {
    fn point_rejection(&self) -> Option<String> {
        matches!(self.step, Step::Factor { .. }).then(|| {
            t!("Requires numeric distance, second point, or option keyword.").into_owned()
        })
    }
}

impl crate::command::DynamicInput for ScaleCommand {
    fn dyn_field(&self) -> DynField {
        match self.step {
            Step::Factor { .. } => DynField::Scalar,
            Step::RefFirst { .. } | Step::RefNew { .. } => DynField::Distance,
            _ => DynField::Point,
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        match self.step {
            Step::Factor { base } => Some(DynSpec {
                anchor: DynAnchor::Point(base),
                fields: vec![DynFieldSpec::new(DynRole::Factor)],
                guide: DynGuide::Radius,
                ref_point: None,
            }),
            Step::RefFirst { base } => Some(DynSpec {
                anchor: DynAnchor::Point(base),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::None,
                ref_point: None,
            }),
            Step::RefNew { base, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(base),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Radius,
                ref_point: None,
            }),
            _ => None,
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        matches!(
            self.step,
            Step::Factor { .. } | Step::RefFirst { .. } | Step::RefNew { .. }
        )
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        match self.step {
            Step::Factor { base } => Some(self.drag_factor(base, cursor)),
            Step::RefNew { base, .. } => Some(base.distance(cursor)),
            _ => None,
        }
    }
}

/// Half the larger side of the extents of `wires`: the cursor distance from
/// the base that drags a factor of 1. 1 when there is no extent.
fn drag_unit(wires: &[WireModel]) -> f64 {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for wire in wires {
        for index in 0..wire.points.len() {
            let point = wire.point_world(index, 1.0);
            if point.is_finite() {
                lo = lo.min(point);
                hi = hi.max(point);
            }
        }
    }
    let half = (hi - lo).max_element() / 2.0;
    if half.is_finite() && half > f64::EPSILON {
        half
    } else {
        1.0
    }
}

#[cfg(test)]
#[path = "scale/scaling_tests.rs"]
mod scaling_tests;

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::command::result::DocumentEdit;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    fn factor(result: Option<CmdResult>) -> f64 {
        match result {
            Some(CmdResult::Edit(DocumentEdit::TransformSelected(
                _,
                EntityTransform::Scale { factor, .. },
            ))) => factor,
            _ => panic!("expected a scale"),
        }
    }

    /// SCALE reads its factor as a factor and its reference lengths as lengths.
    #[test]
    fn scale_reads_its_factor_and_reference_lengths() {
        in_units(4, || {
            let mut command = ScaleCommand::new(vec![], vec![]);
            command.on_point(DVec3::ZERO);
            assert!(
                command.on_text_input("2m").is_none(),
                "a length is no factor"
            );
            assert_eq!(factor(command.on_text_input("=3/2")), 1.5);

            let mut command = ScaleCommand::new(vec![], vec![]);
            command.on_point(DVec3::ZERO);
            command.on_text_input("R");
            command.on_text_input("50cm");
            assert_eq!(factor(command.on_text_input("2m")), 4.0);
        });
    }
}
