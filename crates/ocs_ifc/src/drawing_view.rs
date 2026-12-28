//! The lines of a drawing view of a model, as points in the IFC's own
//! coordinates (millimetres): the view's own frame and scale are its host's.
#[cfg(not(target_arch = "wasm32"))]
use super::shared_projection;
use super::{CadPlan, PlanModel};
#[cfg(not(target_arch = "wasm32"))]
use bim_drawing::input::{ProjectionProfile, ViewFrame};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sight {
    /// Upright: the horizontal direction (a unit vector) that points right in the view.
    Upright([f64; 2]),
    /// Straight down.
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelView {
    pub sight: Sight,
    /// A point of the cutting plane, in metres; `None` sees the whole model from outside.
    pub cut: Option<[f64; 3]>,
    /// How far the view reaches behind its plane, in metres; `None` for everything.
    pub depth: Option<f64>,
}

#[cfg(not(target_arch = "wasm32"))]
/// Room between the model's box and a plane that must not touch it, in metres.
const MARGIN: f64 = 0.001;

impl PlanModel {
    /// The corners of the box round all objects, in the IFC's own coordinates (metres).
    pub fn world_box(&self) -> Option<[[f64; 3]; 2]> {
        let mut out: Option<[[f64; 3]; 2]> = None;
        for (_, _, [lo, hi]) in self.object_boxes() {
            let grown = out.get_or_insert([lo, hi]);
            for k in 0..3 {
                grown[0][k] = grown[0][k].min(lo[k]);
                grown[1][k] = grown[1][k].max(hi[k]);
            }
        }
        out.map(|b| b.map(|p| std::array::from_fn(|k| p[k] + self.anchor[k])))
    }

    /// The web build draws no upright views yet.
    #[cfg(target_arch = "wasm32")]
    pub fn view_lines(&self, _file: &str, _view: &ModelView) -> Result<CadPlan, String> {
        Err("not on the web".into())
    }

    /// What `view` shows of the model: cut and projected lines on the adapter's layers, each
    /// with the elements it belongs to. Nothing in sight gives no lines.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn view_lines(&self, file: &str, view: &ModelView) -> Result<CadPlan, String> {
        let Some([lo, hi]) = self.world_box() else {
            return Ok(CadPlan { entities: Vec::new(), warnings: Vec::new() });
        };
        // How far the box and a plane through `at` lie along the sight.
        let toward = match view.sight {
            Sight::Upright([x, y]) => [-y, x, 0.],
            Sight::Down => [0., 0., -1.],
        };
        let along = |p: [f64; 3]| p[0] * toward[0] + p[1] * toward[1] + p[2] * toward[2];
        let far = |from: [f64; 3], to: [f64; 3]| {
            along(std::array::from_fn(|k| if toward[k] >= 0. { to[k] } else { from[k] }))
        };
        let (near, back) = (far(hi, lo) - MARGIN, far(lo, hi) + MARGIN);
        let plane = view.cut.map_or(near, along);
        if plane >= back {
            return Ok(CadPlan { entities: Vec::new(), warnings: Vec::new() });
        }
        let depth = view.depth.unwrap_or(back - plane).min(back - plane);
        let mut plan = match view.sight {
            Sight::Down => shared_projection::drawing_lines_with_profile(
                self,
                -plane,
                depth,
                ProjectionProfile::Current,
            )?,
            Sight::Upright([x, y]) => {
                // The frame starts below the middle of the box, on the plane.
                let middle = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, 0.];
                let step = plane - along(middle);
                let at = [middle[0] + toward[0] * step, middle[1] + toward[1] * step];
                let frame = ViewFrame::vertical(
                    [at[0] - self.anchor[0], at[1] - self.anchor[1], 0.],
                    [x, y],
                )
                .ok_or("Invalid view direction")?;
                let prepared = self
                    .prepared
                    .prepare_vertical(frame, depth, view.cut.is_some())
                    .map_err(|e| format!("{}: {}", e.code, e.message))?;
                let mut plan = shared_projection::project_prepared(
                    self,
                    &prepared,
                    ProjectionProfile::Current,
                    false,
                    [0., self.anchor[2], 0.],
                )?;
                for line in &mut plan.lines {
                    for p in [&mut line.start, &mut line.end] {
                        *p = [at[0] * 1000. + x * p[0], at[1] * 1000. + y * p[0], p[1]];
                    }
                }
                plan
            }
        };
        let entities = super::materialize_lines(
            std::mem::take(&mut plan.lines),
            file,
            &self.revision,
            self.project_global_id.as_deref(),
            &self.sources,
            false,
        )?;
        Ok(CadPlan { entities, warnings: plan.warnings })
    }
}

/// The hash a loaded model names its file by ([`PlanModel::source_revision`]).
pub fn source_hash(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use document::{types::Vector3, EntityType};
    use crate::{load_model, preview::{Full, Vertical}, CUT_LAYER, TWO_WALLS_FIXTURE};

    fn ends(plan: &CadPlan) -> Vec<[Vector3; 2]> {
        plan.entities
            .iter()
            .map(|e| match e {
                EntityType::Line(l) => [l.start, l.end],
                _ => panic!("line expected"),
            })
            .collect()
    }

    #[test]
    fn views_of_a_model_lie_where_the_model_is() {
        let model = std::sync::Arc::new(load_model(TWO_WALLS_FIXTURE).unwrap());
        assert_eq!(source_hash(TWO_WALLS_FIXTURE), model.source_revision());
        let [lo, hi] = model.world_box().unwrap();
        for right in [[1., 0.], [0., 1.], [-1., 0.], [0.6, 0.8]] {
            let seen = ends(&model.view_lines("a.ifc", &ModelView {
                sight: Sight::Upright(right), cut: None, depth: None,
            }).unwrap());
            assert!(!seen.is_empty());
            // The outline spans the box, seen along the sight.
            let across = |p: [f64; 2]| p[0] * right[0] + p[1] * right[1];
            let corners = [[lo[0], lo[1]], [hi[0], lo[1]], [lo[0], hi[1]], [hi[0], hi[1]]].map(across);
            let drawn: Vec<f64> = seen.iter().flatten().map(|p| across([p.x / 1000., p.y / 1000.])).collect();
            let max = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
            assert!((max(&drawn) - max(&corners)).abs() < 1e-3 && (min(&drawn) - min(&corners)).abs() < 1e-3);
            let z: Vec<f64> = seen.iter().flatten().map(|p| p.z / 1000.).collect();
            assert!((max(&z) - hi[2]).abs() < 1e-3 && (min(&z) - lo[2]).abs() < 1e-3);
        }
        // The section the import dialog draws at the same place has as many lines.
        let section = Vertical { angle: 0., reversed: false, elevation: false };
        let full: Full = section.project(&model, 0., 50.).unwrap();
        let here = model.view_lines("a.ifc", &ModelView {
            sight: Sight::Upright([1., 0.]),
            cut: Some([0., (lo[1] + hi[1]) * 0.5, 0.]),
            depth: None,
        }).unwrap();
        assert_eq!(here.entities.len(), full.len());
        // From above, cut open: the walls' cut outline at their own place.
        let plan = model.view_lines("a.ifc", &ModelView {
            sight: Sight::Down, cut: Some([0., 0., lo[2] + 1.]), depth: None,
        }).unwrap();
        assert!(plan.entities.iter().any(|e| e.common().layer == CUT_LAYER));
        assert!(ends(&plan).iter().flatten().all(|p| p.x / 1000. > lo[0] - 1e-3 && p.x / 1000. < hi[0] + 1e-3));
        // Past the model there is nothing to see.
        let beyond = ModelView { sight: Sight::Upright([1., 0.]), cut: Some([0., hi[1] + 1., 0.]), depth: None };
        assert!(model.view_lines("a.ifc", &beyond).unwrap().entities.is_empty());
    }
}
