//! Where a viewport falls on the pixels of the window.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::scene) struct PhysicalViewport {
    pub(super) size: Size<u32>,
    pub(super) raster: Rectangle,
    pub(super) surface: Rectangle<u32>,
    pub(super) uv_offset: [f32; 2],
    pub(super) uv_scale: [f32; 2],
}

impl PhysicalViewport {
    /// The target pixel the viewport's own textures start at.
    pub(in crate::scene) fn surface_origin(&self) -> [u32; 2] {
        [self.surface.x, self.surface.y]
    }

    /// The fraction of a pixel the frame is drawn at, as bits.
    pub(super) fn origin_bits(&self) -> [u32; 2] {
        [self.raster.x.to_bits(), self.raster.y.to_bits()]
    }

    /// The visible surface rectangle maps 1:1 onto the offscreen raster: the
    /// viewport lies fully inside the window and on whole pixels.
    pub(super) fn surface_matches_raster(&self) -> bool {
        self.uv_scale == [1.0, 1.0]
            && self.raster.x == 0.0
            && self.raster.y == 0.0
            && self.raster.width == self.size.width as f32
            && self.raster.height == self.size.height as f32
    }
}

pub(super) fn physical_viewport(rect: Rectangle, window: Size<u32>) -> PhysicalViewport {
    let x = rect.x.floor();
    let y = rect.y.floor();
    let right = (rect.x + rect.width).ceil();
    let bottom = (rect.y + rect.height).ceil();
    let width = (right - x).max(1.0);
    let height = (bottom - y).max(1.0);
    let left = x.clamp(0.0, window.width as f32);
    let top = y.clamp(0.0, window.height as f32);
    let visible_w = (right.min(window.width as f32) - left).max(0.0);
    let visible_h = (bottom.min(window.height as f32) - top).max(0.0);
    PhysicalViewport {
        size: Size::new(width as u32, height as u32),
        raster: Rectangle {
            x: rect.x - x,
            y: rect.y - y,
            width: rect.width.max(0.0),
            height: rect.height.max(0.0),
        },
        surface: Rectangle {
            x: left as u32,
            y: top as u32,
            width: visible_w as u32,
            height: visible_h as u32,
        },
        uv_offset: [(left - x) / width, (top - y) / height],
        uv_scale: [visible_w / width, visible_h / height],
    }
}

/// Apply a clip-space crop to `view_proj` so the sub-rect of the original
/// view defined by UV offset `(uo, vo)` + scale `(us, vs)` is remapped to
/// NDC `[-1, 1]^2`. Identity transform when the sub-rect is the whole
/// view (`uo=vo=0`, `us=vs=1`). Used by viewports that hang off the
/// canvas — the camera frustum stays at full-vp aspect, but only the
/// visible portion lands in the MSAA target.
pub(super) fn crop_view_proj(view_proj: glam::Mat4, uo: f32, vo: f32, us: f32, vs: f32) -> glam::Mat4 {
    // Build the matrix that maps the visible clip-space sub-rect
    //   x ∈ [2uo - 1, 2(uo+us) - 1]
    //   y ∈ [1 - 2(vo+vs), 1 - 2vo]
    // back to NDC [-1, 1]^2. (Texture v is top-down → camera y flips.)
    let us = us.max(1e-6);
    let vs = vs.max(1e-6);
    let sx = 1.0 / us;
    let sy = 1.0 / vs;
    let tx = (1.0 - 2.0 * uo - us) / us;
    let ty = -(1.0 - 2.0 * vo - vs) / vs;
    let crop = glam::Mat4::from_cols_array(&[
        sx, 0.0, 0.0, 0.0, // col 0
        0.0, sy, 0.0, 0.0, // col 1
        0.0, 0.0, 1.0, 0.0, // col 2
        tx, ty, 0.0, 1.0, // col 3
    ]);
    crop * view_proj
}
