//! Interactive floor plans. A sketch has no conversion path to a CAD plan.
//! Only a completed Current computation owns the original contributor evidence.
use super::{shared_projection, CadPlan, PlanModel, CUT_LAYER};
use bim_drawing::input::ProjectionProfile;
use std::sync::{Arc, Weak};

#[cfg(not(target_arch = "wasm32"))]
pub use bim_drawing::preview::{PlanIndex, Stroke, Unavailable};

#[cfg(not(target_arch = "wasm32"))]
pub fn index(model: &PlanModel) -> Result<PlanIndex, Unavailable> {
    model.prepared.preview_index()
}

#[derive(Debug)]
pub struct Full {
    model: Weak<PlanModel>,
    origin: [f64; 3],
    view: (f64, f64),
    lines: shared_projection::ProjectedLines,
}

impl Full {
    pub fn project(model: &Arc<PlanModel>, cut: f64, depth: f64) -> Result<Self, String> {
        let lines = shared_projection::drawing_lines_for_comparison(
            model,
            cut,
            depth,
            ProjectionProfile::Current,
        )?;
        Ok(Self {
            origin: model.anchor,
            model: Arc::downgrade(model),
            view: (cut, depth),
            lines,
        })
    }

    pub fn warnings(&self) -> &[String] {
        &self.lines.warnings
    }

    pub fn len(&self) -> usize {
        self.lines.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.lines.is_empty()
    }

    /// The same deduplicated strokes the CAD adapter will place, returned
    /// in the local metre frame used by the interactive sketch.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn strokes(&self) -> impl Iterator<Item = Stroke> + '_ {
        let origin = self.origin;
        self.lines.lines.iter().map(move |line| Stroke {
            cut: line.layer == CUT_LAYER,
            ends: [line.start, line.end]
                .map(|p| [p[0] / 1000. - origin[0], p[1] / 1000. - origin[1]]),
        })
    }

    pub fn matches(&self, model: &PlanModel, view: (f64, f64)) -> bool {
        std::ptr::eq(self.model.as_ptr(), model) && self.view == view
    }

    pub(super) fn into_geometry(
        self: Arc<Self>,
        model: &PlanModel,
        cut: f64,
        depth: f64,
    ) -> Result<shared_projection::ProjectedLines, String> {
        if !self.matches(model, (cut, depth)) {
            return Err("The IFC preview belongs to a different model or view.".into());
        }
        if self.is_empty() {
            return Err("No lines at this cut height or within the view depth.".into());
        }
        // Transfer the result identity and the unrounded contributor evidence once.
        Arc::try_unwrap(self)
            .map(|p| p.lines)
            .map_err(|_| "IFC preview still in use.".into())
    }

    pub fn into_plan(
        self: Arc<Self>,
        model: &PlanModel,
        file: &str,
        cut: f64,
        depth: f64,
    ) -> Result<CadPlan, String> {
        super::materialize_with_preview(
            model,
            file,
            cut,
            depth,
            ProjectionProfile::Current,
            false,
            Some(self),
        )
        .map(|p| p.0)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{load_model, TWO_WALLS_FIXTURE};
    #[test]
    fn ifc_preview_cannot_commit_other_model_or_height() {
        let m = Arc::new(load_model(TWO_WALLS_FIXTURE).unwrap());
        let other = load_model(TWO_WALLS_FIXTURE).unwrap();
        let full = Arc::new(Full::project(&m, 1.2, 1.5).unwrap());
        assert!(!full.is_empty());
        assert!(!full.matches(&other, (1.2, 1.5)));
        assert!(!full.matches(&m, (1.21, 1.5)));
        assert!(!full.matches(&m, (1.2, 1.51)));
        assert!(full.into_plan(&other, "two.ifc", 1.2, 1.5).is_err());
    }
    #[test]
    fn ifc_preview_reuses_the_complete_plan() {
        let m = Arc::new(load_model(TWO_WALLS_FIXTURE).unwrap());
        let index = index(&m).unwrap();
        assert!(!index.sketch(1.2, 1.5).unwrap().is_empty());
        let full = Arc::new(Full::project(&m, 1.2, 1.5).unwrap());
        let strokes = full.strokes().collect::<Vec<_>>();
        let cad = full.into_plan(&m, "two.ifc", 1.2, 1.5).unwrap();
        let direct = crate::cad_plan(&m, "two.ifc", 1.2, 1.5).unwrap();
        assert_eq!(cad.entities.len(), strokes.len());
        assert_eq!(
            format!("{:?}", cad.entities),
            format!("{:?}", direct.entities)
        );
    }
}
