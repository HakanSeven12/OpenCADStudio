//! What a paper viewport's complex linetypes are walked at: PSLTSCALE's
//! factor, and not at all where the pattern is under a pixel of the sheet.
//! Both are baked once the view settles, as the factor always was.

use document::types::Handle;
use document::EntityType;

use crate::scene::Scene;

/// How the complex linetypes of a viewport's set are walked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportLt {
    /// PSLTSCALE's factor on the pattern: 1 / the viewport's scale.
    pub factor: f32,
    /// A pattern shorter than this, in model units, is not walked: it is
    /// under a pixel of the sheet. 0 walks every pattern.
    pub min_period: f64,
}

impl ViewportLt {
    /// The factor alone: every pattern walked.
    pub fn plain(factor: f32) -> Self {
        Self {
            factor,
            min_period: 0.0,
        }
    }

    /// What a resident set and the tessellation memo are keyed on.
    pub fn key(&self) -> u64 {
        u64::from(self.factor.to_bits()).rotate_left(32)
            ^ self
                .min_period
                .to_bits()
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// One viewport's bake: its factor and the sheet's pixel when its view last
/// settled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewportLtBake {
    factor: f32,
    /// One sheet pixel in sheet units, rounded down to a power of two so a
    /// small zoom keeps the bake; 0 when no pixel applies (a plot).
    pixel: f64,
}

impl Scene {
    /// One sheet pixel in sheet units, rounded down to a power of two; `None`
    /// off a sheet or before a frame of it.
    fn sheet_pixel(&self) -> Option<f64> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let pixel = f64::from(self.layout_world_per_pixel()?);
        (pixel.is_finite() && pixel > 0.0).then(|| pixel.log2().floor().exp2())
    }

    /// How `viewport`'s complex linetypes are walked. What it baked stays
    /// while the view moves; once it settles, a new factor or a new pixel
    /// bakes again. A drawing with no complex linetype gets `None`, which
    /// leaves its resident set alone. `plot` takes the current factor and
    /// walks every pattern.
    pub(super) fn viewport_complex_lt(&self, viewport: Handle, plot: bool) -> Option<ViewportLt> {
        if !crate::catalog::linetypes::defines_complex_lt(&self.session.document) {
            return None;
        }
        let plot = plot || self.tessellation.complex_lt_plot.get();
        let factor = self.viewport_psltscale_factor(viewport)?;
        // A perspective view has no one pixel size.
        let perspective = matches!(
            self.session.document.get_entity(viewport),
            Some(EntityType::Viewport(vp)) if vp.status.perspective
        );
        let pixel = if plot || perspective {
            0.0
        } else {
            self.sheet_pixel().unwrap_or(0.0)
        };
        let moving = !plot && self.navigating_lod();
        let mut baked = self.tessellation.viewport_complex_lt_baked.borrow_mut();
        let holds = baked
            .get(&viewport)
            .is_some_and(|bake| moving || (bake.factor == factor && bake.pixel == pixel));
        if !holds {
            baked.insert(viewport, ViewportLtBake { factor, pixel });
            // Hit-testing reads the projected copy of the old set.
            self.caches
                .paper_projected_cache
                .borrow_mut()
                .remove(&viewport);
        }
        let bake = baked[&viewport];
        Some(ViewportLt {
            factor: bake.factor,
            min_period: bake.pixel * f64::from(bake.factor),
        })
    }
}
