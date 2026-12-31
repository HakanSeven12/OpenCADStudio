//! Bound only the GPU overlay of a large plan. Selection, snapping, editing and
//! plotting continue to use the complete drawing.

use crate::scene::{ViewportInstance, WireModel};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OverlayWindow {
    bounds: [f64; 4],
    pub(super) world_per_pixel: f64,
}

impl OverlayWindow {
    /// How far a view zooms into the window held before a smaller one is made.
    const TIGHTEN_AT: f64 = 8.0;

    pub(super) fn for_view(inst: &ViewportInstance) -> Option<Self> {
        let camera = &inst.camera;
        let rect = inst.screen_rect;
        if inst.render_mode != document::entities::ViewportRenderMode::Wireframe2D
            || camera.projection != super::camera::Projection::Orthographic
            || (camera.rotation * glam::Vec3::Z).truncate() != glam::Vec2::ZERO
            || rect.width < 1.0
            || rect.height < 1.0
        {
            return None;
        }
        // Use the entire viewport even where the sheet clips it. A sheet pan
        // can then bring that portion back into view without another upload.
        let half_h = f64::from(camera.ortho_size());
        let aspect = f64::from(rect.width) / f64::from(rect.height);
        let right = (camera.rotation * glam::Vec3::X).abs().as_dvec3();
        let up = (camera.rotation * glam::Vec3::Y).abs().as_dvec3();
        let half = (right * aspect + up) * half_h;
        if !camera.target.is_finite() || !half.is_finite() || half.x <= 0.0 || half.y <= 0.0 {
            return None;
        }
        let lo = camera.target - half;
        let hi = camera.target + half;
        Some(Self {
            bounds: [lo.x, lo.y, hi.x, hi.y],
            world_per_pixel: 2.0 * half_h / f64::from(rect.height),
        })
    }

    pub(super) fn content_id(self, source: u64) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = rustc_hash::FxHasher::default();
        (
            source,
            self.bounds.map(f64::to_bits),
            self.world_per_pixel.to_bits(),
        )
            .hash(&mut hash);
        hash.finish() | 1
    }

    /// Only thin strokes (at most eight logical pixels in half-width) are
    /// indexed. Leave room for their scaled caps and antialiasing, including
    /// the model lineweight boost and the rounding of the view transform.
    pub(super) fn draw_bounds(self, weight_scale: f32) -> [f64; 4] {
        let [x0, y0, x1, y1] = self.bounds;
        let pixels = 64.0 * f64::from(weight_scale.abs()).max(1.0);
        let rounding = x0.abs().max(y0.abs()).max(x1.abs()).max(y1.abs());
        let pad = pixels * self.world_per_pixel + rounding * 16.0 * f64::from(f32::EPSILON);
        [x0 - pad, y0 - pad, x1 + pad, y1 + pad]
    }

    pub(super) fn padded(self) -> Self {
        self.with_margin(0.5)
    }

    pub(super) fn with_margin(self, fraction: f64) -> Self {
        let [x0, y0, x1, y1] = self.bounds;
        let (dx, dy) = ((x1 - x0) * fraction, (y1 - y0) * fraction);
        Self {
            bounds: [x0 - dx, y0 - dy, x1 + dx, y1 + dy],
            ..self
        }
    }

    pub(super) fn covers(self, view: Self) -> bool {
        self.miss(view).is_none()
    }

    pub(super) fn miss(self, view: Self) -> Option<&'static str> {
        let [x0, y0, x1, y1] = view.bounds;
        // Tighten the working set again after a substantial zoom in. Not
        // sooner: what is held was drawn at the scale it was made for, and
        // letting go of it at twice that scale had every "in, in, out, out"
        // of the wheel upload everything again, both ways (#5862).
        if view.world_per_pixel * Self::TIGHTEN_AT < self.world_per_pixel {
            Some("tighten")
        } else if view.world_per_pixel > self.world_per_pixel * 2.0 {
            Some("expand")
        } else if self.bounds[0] <= x0 && self.bounds[1] <= y0
            && self.bounds[2] >= x1 && self.bounds[3] >= y1
        {
            None
        } else {
            Some("bounds")
        }
    }

    /// The stub box includes the translated centre lines of every child,
    /// but the width is on the children. Inspect a shared prototype once
    /// per window, including widths of any nested copies.
    fn stroke_margin(
        self,
        wire: &WireModel,
        margins: &mut rustc_hash::FxHashMap<*const Vec<WireModel>, f64>,
    ) -> f64 {
        let [x0, y0, x1, y1] = wire.aabb;
        if !wire.aabb.iter().all(|v| v.is_finite())
            || x0 > x1
            || y0 > y1
            || wire.point_marker.is_some()
            || !wire.world_width.is_finite()
            || !wire.line_weight_px.is_finite()
        {
            return f64::INFINITY;
        }
        let rounding = f64::from(x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs()) * f32::EPSILON);
        if let Some(stub) = wire.stub() {
            // A transformed instance can also scale the prototype's strokes.
            if stub.linear.is_some() {
                return f64::INFINITY;
            }
            let id = Arc::as_ptr(&stub.prototype);
            if let Some(margin) = margins.get(&id) {
                return rounding + margin;
            }
            let mut margin = 0.0_f64;
            for child in stub.prototype.iter() {
                if !child.text_verts.is_empty() {
                    margin = f64::INFINITY;
                    break;
                }
                margin = margin.max(self.stroke_margin(child, margins));
            }
            margins.insert(id, margin);
            return rounding + margin;
        }
        let stroke = f64::from(wire.line_weight_px.abs().max(-wire.world_width).max(1.0));
        let band = f64::from(wire.world_width.max(0.0)) * crate::entities::common::MITER_LIMIT;
        rounding + band + stroke * self.world_per_pixel * 2.0
    }

    pub(super) fn intersects(
        self,
        wire: &WireModel,
        margins: &mut rustc_hash::FxHashMap<*const Vec<WireModel>, f64>,
    ) -> bool {
        let [x0, y0, x1, y1] = wire.aabb;
        let pad = self.stroke_margin(wire, margins);
        if !pad.is_finite() {
            return true;
        }
        let [left, bottom, right, top] = self.bounds;
        if f64::from(x1) + pad >= left
            && f64::from(y1) + pad >= bottom
            && f64::from(x0) - pad <= right
            && f64::from(y0) - pad <= top
        {
            return true;
        }
        // Glyphs can extend past the host's linework. Only reject when
        // every vertex is strictly outside the same edge. This keeps a
        // label straddling the window even if none of its corners is inside.
        if wire.text_verts.is_empty() {
            return false;
        }
        self.crosses(wire.text_verts.iter().map(|v| (v.pos, v.pos_low)), pad)
    }

    pub(super) fn contains_image(self, image: &crate::scene::ImageModel) -> bool {
        // The vertices have already been placed in world coordinates, even
        // for an image in a rotated XREF or a clipped block.
        image.verts.is_empty() || self.crosses(image.verts.iter().map(|v| (v.pos, v.pos_low)), 0.0)
    }

    fn crosses(self, vertices: impl Iterator<Item = ([f32; 3], [f32; 3])>, pad: f64) -> bool {
        let [left, bottom, right, top] = self.bounds;
        let mut outside = 0b1111_u8;
        let pad = pad.max(4.0 * self.world_per_pixel);
        for (high, low) in vertices {
            let x = f64::from(high[0]) + f64::from(low[0]);
            let y = f64::from(high[1]) + f64::from(low[1]);
            if !x.is_finite() || !y.is_finite() {
                return true;
            }
            outside &= u8::from(x < left - pad)
                | (u8::from(x > right + pad) << 1)
                | (u8::from(y < bottom - pad) << 2)
                | (u8::from(y > top + pad) << 3);
            if outside == 0 {
                return true;
            }
        }
        false
    }
}

/// Broad phase for repeated windows of one model. Keep the four coordinates
/// together instead of walking the full wire and prototype data on each pan.
pub(super) struct OverlayIndex {
    source: std::sync::Weak<Vec<WireModel>>,
    entries: Vec<Extent>,
}

struct Extent {
    bounds: [f32; 4],
    margin: f32,
}

impl OverlayIndex {
    pub(super) fn build(source: &Arc<Vec<WireModel>>) -> Option<Self> {
        if source.is_empty() || source.len() > (8 << 20) / std::mem::size_of::<Extent>() {
            return None;
        }
        let mut entries = Vec::new();
        entries.try_reserve_exact(source.len()).ok()?;
        let unit = OverlayWindow {
            bounds: [0.; 4],
            world_per_pixel: 1.,
        };
        let mut margins = rustc_hash::FxHashMap::default();
        for wire in source.iter() {
            // Rounding and model widths are constant, pixel strokes grow
            // linearly. This upper bound also holds for a maximum over
            // nested prototypes. Round generously when packing it into f32.
            let margin = if wire.text_verts.is_empty() {
                (unit.stroke_margin(wire, &mut margins) * 2.0) as f32
            } else {
                f32::INFINITY // labels can lie outside their host
            };
            entries.push(Extent {
                bounds: wire.aabb,
                margin,
            });
        }
        Some(Self {
            source: Arc::downgrade(source),
            entries,
        })
    }

    pub(super) fn test<'a>(
        index: Option<&'a Self>,
        wires: &'a [WireModel],
        window: Option<OverlayWindow>,
    ) -> impl FnMut(usize) -> bool + 'a {
        // An order may survive a regenerated source with the same content
        // key. Only the original immutable allocation can use its extents.
        let index = index.filter(|i| {
            i.source
                .upgrade()
                .is_some_and(|s| std::ptr::eq(s.as_slice(), wires))
        });
        let mut margins = rustc_hash::FxHashMap::default();
        move |slot| {
            let Some(view) = window else { return true };
            if let Some(index) = index {
                let entry = &index.entries[slot];
                let [x0, y0, x1, y1] = entry.bounds.map(f64::from);
                let [left, bottom, right, top] = view.bounds;
                if x1 >= left && y1 >= bottom && x0 <= right && y0 <= top {
                    return true;
                }
                let pad = f64::from(entry.margin) * view.world_per_pixel.max(1.);
                if x1 + pad < left || y1 + pad < bottom || x0 - pad > right || y0 - pad > top {
                    return false;
                }
            }
            // Borderline, unbounded and text cases use the exact test.
            view.intersects(&wires[slot], &mut margins)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_windows_match_exact_edges_text_widths_and_instances() {
        use crate::display::instance_model::{prototype_aabb, stub_wire};
        let line = WireModel {
            aabb: [99., 10., 100., 10.],
            world_width: 4.,
            ..WireModel::default()
        };
        let base = Arc::new(vec![line.clone()]);
        let nested = stub_wire(Arc::clone(&base), prototype_aabb(&base), [21., 0., 0.], 0.);
        let shared = Arc::new(vec![nested]);
        let placed = stub_wire(
            Arc::clone(&shared),
            prototype_aabb(&shared),
            [-99., 0., 0.],
            0.,
        );
        let mut pixel = line.clone();
        pixel.world_width = -12.;
        let mut label = line.clone();
        let mut glyph: crate::scene::pipeline::text_gpu::TextVertex = bytemuck::Zeroable::zeroed();
        for x in [-50., 150.] {
            glyph.pos = [x, 10., 0.];
            label.geom_mut().text_verts.push(glyph);
        }
        let mut invalid = line.clone();
        invalid.aabb[1] = f32::NAN;
        let source = Arc::new(vec![line, placed, pixel, label, invalid]);
        let index = OverlayIndex::build(&source).unwrap();
        for world_per_pixel in [0.00001, 0.1, 1., 1.01, 2., 200.] {
            for x in [-5000., -50., 0., 20., 73., 79., 100., 101., 125., 9000.] {
                let w = OverlayWindow {
                    bounds: [x, 0., x + 20., 20.],
                    world_per_pixel,
                };
                let mut test = OverlayIndex::test(Some(&index), &source, Some(w));
                for (i, wire) in source.iter().enumerate() {
                    assert_eq!(test(i), w.intersects(wire, &mut Default::default()));
                }
            }
        }
    }

    #[test]
    fn an_index_is_never_used_for_another_or_reallocated_source() {
        let w = OverlayWindow {
            bounds: [0., 0., 1., 1.],
            world_per_pixel: 0.01,
        };
        let a = WireModel { aabb: [100., 100., 101., 101.], ..WireModel::default() };
        let mut original = Arc::new(vec![a]);
        let index = OverlayIndex::build(&original).unwrap();
        let keep = |data: &[WireModel]| OverlayIndex::test(Some(&index), data, Some(w))(0);
        assert!(!keep(&original));
        let other = WireModel { aabb: [0., 0., 1., 1.], ..WireModel::default() };
        assert!(keep(std::slice::from_ref(&other)));
        Arc::make_mut(&mut original)[0] = other;
        assert!(keep(&original));
        assert!(OverlayIndex::build(&Arc::new(Vec::new())).is_none());
    }

    #[test]
    fn a_label_beyond_its_linework_can_still_cross_the_view() {
        let view = OverlayWindow {
            bounds: [0., 0., 20., 20.],
            world_per_pixel: 0.1,
        };
        let mut margins = rustc_hash::FxHashMap::default();
        let mut wire = WireModel { aabb: [100., 100., 120., 120.], ..WireModel::default() };
        let mut glyph: crate::scene::pipeline::text_gpu::TextVertex = bytemuck::Zeroable::zeroed();
        glyph.pos = [100., 10., 0.];
        wire.geom_mut().text_verts.push(glyph);
        assert!(!view.intersects(&wire, &mut margins));
        glyph.pos = [-100., 10., 0.];
        wire.geom_mut().text_verts.push(glyph);
        assert!(view.intersects(&wire, &mut margins));
        wire.geom_mut().text_verts[1].pos = [f32::NAN, 10., 0.];
        assert!(view.intersects(&wire, &mut margins));
    }

    #[test]
    fn nested_copies_keep_the_prototype_stroke_at_the_view_boundary() {
        use crate::display::instance_model::{prototype_aabb, stub_wire};
        let view = OverlayWindow {
            bounds: [0., 0., 20., 20.],
            world_per_pixel: 0.1,
        };
        let mut margins = rustc_hash::FxHashMap::default();
        let wire = WireModel {
            aabb: [99., 10., 100., 10.],
            world_width: 4.,
            ..WireModel::default()
        };
        let base = Arc::new(vec![wire]);
        let nested = stub_wire(Arc::clone(&base), prototype_aabb(&base), [21., 0., 0.], 0.);
        let shared = Arc::new(vec![nested]);
        let place = |dx| {
            stub_wire(
                Arc::clone(&shared),
                prototype_aabb(&shared),
                [dx, 0., 0.],
                0.,
            )
        };
        assert!(!view.intersects(&place(1000.), &mut margins));
        assert!(view.intersects(&place(-99.), &mut margins));
        assert!(view.intersects(&place(-110.), &mut margins));
        assert_eq!(margins.len(), 2);
    }

    #[test]
    fn smaller_pan_margin_preserves_content_and_changes_the_window_key() {
        let x = 6_500_000.;
        let view = OverlayWindow {
            bounds: [x, 0., x + 80., 40.],
            world_per_pixel: 0.05,
        };
        let held = view.with_margin(0.125);
        assert_eq!(held.bounds, [x - 10., -5., x + 90., 45.]);
        assert!(held.covers(view));
        assert_ne!(held.content_id(1), view.padded().content_id(1));
        assert!(held.covers(OverlayWindow { bounds: [x + 10., 5., x + 90., 45.], ..view }));
        assert!(!held.covers(OverlayWindow { bounds: [x + 11., 5., x + 91., 45.], ..view }));
        let mut margins = rustc_hash::FxHashMap::default();
        for aabb in [[x - 90., 1., x + 120., 1.], [x, 40., x + 80., 40.]] {
            let wire = WireModel { aabb: aabb.map(|v| v as f32), ..WireModel::default() };
            assert!(held.intersects(&wire, &mut margins));
        }
    }

    #[test]
    fn overlay_window_reports_the_reason_only_outside_the_reuse_limits() {
        let view = OverlayWindow { bounds: [0., 0., 1., 1.], world_per_pixel: 1. };
        let held = view.padded();
        let at = |world_per_pixel| held.miss(OverlayWindow { world_per_pixel, ..view });
        assert_eq!(at(1. / 8.), None);
        assert_eq!(at(2.), None);
        assert_eq!(at(0.1), Some("tighten"));
        assert_eq!(at(2.1), Some("expand"));
        assert_eq!(held.miss(OverlayWindow { bounds: [3., 0., 4., 1.], ..view }), Some("bounds"));
    }

    #[test]
    fn plan_window_retains_crossing_geometry_and_reuses_small_pans() {
        let view = OverlayWindow {
            bounds: [6_500_000.0, 0.0, 6_500_100.0, 100.0],
            world_per_pixel: 0.1,
        };
        let held = view.padded();
        assert_ne!(held.content_id(1), held.content_id(2));
        assert_ne!(held.content_id(1), view.content_id(1));
        assert!(held.covers(OverlayWindow {
            bounds: [6_500_015.0, 0.0, 6_500_115.0, 100.0],
            ..view
        }));
        assert!(!held.covers(OverlayWindow {
            bounds: [6_500_100.0, 0.0, 6_500_200.0, 100.0],
            ..view
        }));
        assert!(!held.covers(OverlayWindow {
            world_per_pixel: 0.01,
            ..view
        }));
        // Two steps in and two out again stay on the same upload.
        for world_per_pixel in [0.05, 0.025, 0.05, 0.1] {
            let half = 500.0 * world_per_pixel;
            assert!(held.covers(OverlayWindow {
                bounds: [6_500_050.0 - half, 50.0 - half, 6_500_050.0 + half, 50.0 + half],
                world_per_pixel,
            }));
        }
        let mut wire = WireModel {
            aabb: [6_400_000.0, 20.0, 6_600_000.0, 20.0],
            ..WireModel::default()
        };
        let mut margins = rustc_hash::FxHashMap::default();
        assert!(held.intersects(&wire, &mut margins));
        wire.aabb = [6_510_000.0, 20.0, 6_510_010.0, 30.0];
        assert!(!held.intersects(&wire, &mut margins));
        wire.aabb = WireModel::UNBOUNDED_AABB;
        assert!(held.intersects(&wire, &mut margins));
    }
}
