//! Upright drawings use local horizontal paper coordinates and IFC Z.
//! An elevation starts outside the model. A section can cross the model.
use super::PlanModel;
#[cfg(not(target_arch = "wasm32"))]
use super::{Full, PlanIndex, Unavailable};
#[cfg(not(target_arch = "wasm32"))]
use bim_drawing::input::{ProjectionProfile, ViewFrame};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertical {
    pub angle: f64,
    pub reversed: bool,
    pub elevation: bool,
}

impl Vertical {
    pub fn right(self) -> [f64; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        let k = if self.reversed { -1. } else { 1. };
        [c * k, s * k].map(|x| if x.abs() < 1e-14 { 0. } else { x })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn frame(self, model: &PlanModel, offset: f64) -> Result<ViewFrame, String> {
        let [x, y] = self.right();
        let [cx, cy] = center(model);
        ViewFrame::vertical([cx + y * offset, cy - x * offset, 0.], [x, y])
            .ok_or_else(|| "Invalid section angle or offset".to_string())
    }

    pub fn radius(self, model: &PlanModel) -> f64 {
        let [cx, cy] = center(model);
        let mut r = 1f64;
        for b in model
            .prepared
            .objects()
            .iter()
            .filter_map(|o| o.bounds_local_metres.as_ref())
        {
            for px in [b.min_metres[0], b.max_metres[0]] {
                for py in [b.min_metres[1], b.max_metres[1]] {
                    r = r.max((px - cx).hypot(py - cy));
                }
            }
        }
        r * 1.14
    }
    pub fn range(self, model: &PlanModel) -> [f64; 2] {
        let [cx, cy] = center(model);
        let [x, y] = self.right();
        let mut range = [f64::INFINITY, f64::NEG_INFINITY];
        for b in model
            .prepared
            .objects()
            .iter()
            .filter_map(|o| o.bounds_local_metres.as_ref())
        {
            for px in [b.min_metres[0], b.max_metres[0]] {
                for py in [b.min_metres[1], b.max_metres[1]] {
                    let d = (px - cx) * y - (py - cy) * x;
                    range = [range[0].min(d), range[1].max(d)];
                }
            }
        }
        if !range[0].is_finite() {
            return [-1., 1.];
        }
        [range[0] - 0.05, range[1] + 0.05]
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn index(self, model: &PlanModel) -> Result<PlanIndex, Unavailable> {
        let frame = self
            .frame(model, 0.)
            .map_err(|_| Unavailable::InvalidInput)?;
        model.prepared.vertical_index(&frame)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn project(self, model: &Arc<PlanModel>, offset: f64, depth: f64) -> Result<Full, String> {
        let plan = model
            .prepared
            .prepare_vertical(self.frame(model, offset)?, depth, !self.elevation)
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let origin = [0., model.anchor[2], 0.];
        let lines = crate::shared_projection::project_prepared(
            model,
            &plan,
            ProjectionProfile::Current,
            false,
            origin,
        )?;
        Ok(Full {
            model: Arc::downgrade(model),
            origin,
            view: (offset, depth),
            lines,
        })
    }
}

pub(super) fn center(model: &PlanModel) -> [f64; 2] {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for b in model
        .prepared
        .objects()
        .iter()
        .filter_map(|o| o.bounds_local_metres.as_ref())
    {
        for k in 0..2 {
            lo[k] = lo[k].min(b.min_metres[k]);
            hi[k] = hi[k].max(b.max_metres[k]);
        }
    }
    std::array::from_fn(|k| {
        if lo[k].is_finite() {
            (lo[k] + hi[k]) * 0.5
        } else {
            0.
        }
    })
}
