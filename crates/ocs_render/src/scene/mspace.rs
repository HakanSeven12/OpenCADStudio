// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::*;

/// Canvas-local extent of a floating viewport, including the outline used by
/// the render stencil for VPCLIP. Rectangular viewports need no polygon.
#[derive(Clone)]
pub struct ViewportScreenRegion {
    pub rect: iced::Rectangle,
    outline: Vec<[f32; 2]>,
}

impl ViewportScreenRegion {
    pub fn contains(&self, point: iced::Point) -> bool {
        (self.rect.x..=self.rect.x + self.rect.width).contains(&point.x)
            && (self.rect.y..=self.rect.y + self.rect.height).contains(&point.y)
            && (self.outline.is_empty()
                || pick::xclip::point_in_poly(point.x, point.y, &self.outline))
    }

    pub fn has_outline(&self) -> bool {
        !self.outline.is_empty()
    }

    /// The canvas scissor handles the rectangular extent. Split a stroke at
    /// each crossing of a nonrectangular boundary, including concave notches.
    pub fn stroke_segments(
        &self,
        a: iced::Point,
        b: iced::Point,
        mut emit: impl FnMut(iced::Point, iced::Point),
    ) {
        if self.outline.is_empty() {
            emit(a, b);
            return;
        }
        let delta = b - a;
        for (start, end) in
            pick::xclip::clip_segment_params([a.x, a.y, 0.0], [b.x, b.y, 0.0], &self.outline)
        {
            emit(a + delta * start, a + delta * end);
        }
    }

    /// Whether a filled cursor decoration fits the stencil. The frame itself
    /// clips rectangular viewports, including decorations touching an edge.
    pub fn fits_outline(&self, center: iced::Point, radius: f32) -> bool {
        if self.outline.is_empty() {
            return true;
        }
        let p = glam::Vec2::new(center.x, center.y);
        self.contains(center)
            && self
                .outline
                .iter()
                .zip(self.outline.iter().cycle().skip(1))
                .all(|(a, b)| {
                    let a = glam::Vec2::from(*a);
                    let ab = glam::Vec2::from(*b) - a;
                    let t = ((p - a).dot(ab) / ab.length_squared().max(f32::MIN_POSITIVE))
                        .clamp(0.0, 1.0);
                    p.distance_squared(a + t * ab) >= radius * radius
                })
    }
}

impl Scene {
    // ── MSPACE helpers ───────────────────────────────────────────────────

    /// Convert a **paper-space** world coordinate to **model-space** using the
    /// geometry of the currently active viewport.  Returns the input unchanged
    /// when there is no active viewport.
    /// Convert a paper-space point to model space (precise at UTM scale).
    pub fn paper_to_model(&self, paper_pt: glam::DVec3) -> glam::DVec3 {
        let vp_handle = match self.session.active_viewport {
            Some(h) => h,
            None => return paper_pt,
        };
        let vp = match self.session.document.get_entity(vp_handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => return paper_pt,
        };
        // Uses the viewport's own `view_target` — kept valid by
        // `normalize_active_viewport_view` on entry, which folds a stale UTM
        // saved view onto the auto-fit centre so the display, pan/zoom and this
        // inverse all agree. Cheap (no per-call camera rebuild).
        let scale = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        if scale.abs() < 1e-9 {
            return paper_pt;
        }
        let tx = vp.view_target.x;
        let ty = vp.view_target.y;
        let pcx = vp.center.x;
        let pcy = vp.center.y;
        glam::DVec3::new(
            (paper_pt.x - pcx) / scale + tx,
            (paper_pt.y - pcy) / scale + ty,
            paper_pt.z,
        )
    }

    /// Inverse of [`paper_to_model`]: map a model-space point to the paper
    /// sheet through the active viewport. Returns the input unchanged when
    /// there is no active viewport. Kept as the inverse companion to
    /// `paper_to_model`; in-viewport overlays now project via the viewport
    /// camera ([`viewport_edit_frame`]) rather than mapping onto the sheet.
    #[allow(dead_code)]
    pub fn model_to_paper(&self, model_pt: glam::DVec3) -> glam::DVec3 {
        let vp_handle = match self.session.active_viewport {
            Some(h) => h,
            None => return model_pt,
        };
        let vp = match self.session.document.get_entity(vp_handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => return model_pt,
        };
        let scale = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        glam::DVec3::new(
            (model_pt.x - vp.view_target.x) * scale + vp.center.x,
            (model_pt.y - vp.view_target.y) * scale + vp.center.y,
            model_pt.z,
        )
    }

    /// In-viewport (MSPACE) editing frame: the active floating viewport's own
    /// camera — *exactly* the one the GPU renders its content with
    /// ([`camera_for_viewport`]) — together with the viewport's full screen
    /// rectangle in canvas pixels ([`viewport_screen_rect`]).
    ///
    /// This is the unified editing adapter (the "süzgeç"). Inside a viewport,
    /// editing IS model-space: treat the returned camera as *the* camera, the
    /// returned rect as *the* pane, and the cursor relative to that rect — then
    /// the existing model-space snap / hit-test / grip / preview / plane-pick
    /// code runs unchanged and lands on the same pixels the GPU draws. Results
    /// come back as model coordinates directly (no paper round-trip).
    ///
    /// Because the camera is the real GPU camera, this tracks the viewport's
    /// pan / zoom / twist / oblique view correctly — unlike a linear
    /// paper-projection, whose auto-fit / saved-view / crop divergence left the
    /// snap stale after pan/zoom. Returns `None` when not editing inside a
    /// floating viewport, or the camera / rect cannot be derived.
    pub fn viewport_edit_frame(
        &self,
        canvas_px: (f32, f32),
    ) -> Option<(view::camera::Camera, iced::Rectangle)> {
        self.viewport_edit_frame_for(self.session.active_viewport?, canvas_px)
    }

    /// Camera and canvas rectangle for snapping through an inactive viewport.
    pub fn viewport_edit_frame_for(
        &self,
        vp_handle: Handle,
        canvas_px: (f32, f32),
    ) -> Option<(view::camera::Camera, iced::Rectangle)> {
        let cam = self.camera_for_viewport(vp_handle)?;
        let full = self.viewport_screen_rect(vp_handle, canvas_px)?;
        Some((cam, full))
    }

    pub fn viewport_screen_region(
        &self,
        handle: Handle,
        canvas: (f32, f32),
    ) -> Option<ViewportScreenRegion> {
        let rect = self.viewport_screen_rect(handle, canvas)?;
        let mut outline = Vec::new();
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) {
            if crate::entities::viewport::is_clipped(vp) {
                outline = self.viewport_clip_boundary_ndc(handle, 0.0, 0.0, 1.0, 1.0);
                for [x, y] in &mut outline {
                    *x = rect.x + (1.0 + *x) * 0.5 * rect.width;
                    *y = rect.y + (1.0 - *y) * 0.5 * rect.height;
                }
            }
        }
        Some(ViewportScreenRegion { rect, outline })
    }

    /// Planar paper/model mapping derived from the viewport's display camera.
    /// Oblique and perspective views have no supported planar mapping.
    pub fn viewport_frame(
        &self,
        vp_handle: Handle,
    ) -> Option<crate::scene::viewport_ref::ViewportFrame> {
        use crate::scene::viewport_ref::ViewportFrame;

        let (paper_center, vp_height, locked, view_direction, twist) =
            match self.session.document.get_entity(vp_handle) {
                Some(EntityType::Viewport(vp)) => (
                    glam::DVec2::new(vp.center.x, vp.center.y),
                    vp.height,
                    vp.status.locked,
                    vp.view_direction,
                    vp.twist_angle,
                ),
                _ => return None,
            };
        if !paper_center.is_finite() || !vp_height.is_finite() || vp_height < 1e-9 {
            return None;
        }
        let cam = self.camera_for_viewport(vp_handle)?;
        if cam.projection != view::camera::Projection::Orthographic {
            return None;
        }
        // Screen right/up of the viewport camera, in model space. A plan
        // view (both in the model XY plane, right-handed, possibly twisted)
        // maps model XY straight onto the sheet; any other view (an
        // elevation, an isometric) first turns model space into its view
        // plane, with the twist in those rows. Both, and the height below,
        // come from the view the camera is made from, in f64: the camera
        // holds them in f32, and what was measured through the viewport came
        // out off by that much, by an amount that changed with the processor.
        let view = self.viewport_view(vp_handle)?;
        let rotation = Self::view_rotation64(view_direction, twist);
        let right = rotation * glam::DVec3::X;
        let up = rotation * glam::DVec3::Y;
        if !right.is_finite() || !up.is_finite() {
            return None;
        }
        let normal = right.cross(up);
        let plan_view = right.z.abs() <= 1e-6 && up.z.abs() <= 1e-6 && normal.z >= 1.0 - 1e-6;
        let plan = if plan_view {
            glam::DMat3::IDENTITY
        } else {
            glam::DMat3::from_cols(right, up, normal).transpose()
        };
        // Model units visible across the viewport's height -> paper per model.
        let model_height = view.height;
        if !model_height.is_finite() || model_height < 1e-12 {
            return None;
        }
        let scale = vp_height / model_height;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        // `ViewportFrame` rotates model geometry by `twist` (CCW) before
        // scaling; the row that produces the paper X component is `right`, so
        // cos(twist) = right.x and sin(twist) = -right.y.
        let twist = if plan_view { (-right.y).atan2(right.x) } else { 0.0 };
        Some(ViewportFrame {
            viewport: vp_handle,
            paper_center,
            model_target: (plan * cam.target).truncate(),
            scale,
            twist,
            locked,
            plan,
        })
    }

    /// ALIGNSPACE: move a plan-view viewport's view so `model[k]` shows at
    /// `paper[k]`. One pair pans; two pairs also set the scale and twist.
    /// Returns `false` for an unsupported or locked viewport, or coincident
    /// points.
    pub fn align_viewport_view(
        &mut self,
        vp_handle: Handle,
        model: &[glam::DVec2],
        paper: &[glam::DVec2],
    ) -> bool {
        use crate::scene::viewport_ref::ViewportFrame;
        let Some(frame) = self.viewport_frame(vp_handle).filter(ViewportFrame::is_plan) else {
            return false;
        };
        if frame.locked {
            return false;
        }
        let (scale, twist) = match (model, paper) {
            ([m1, m2], [p1, p2]) => {
                let (dm, dp) = (*m2 - *m1, *p2 - *p1);
                if dm.length() < 1e-12 || dp.length() < 1e-12 {
                    return false;
                }
                (
                    dp.length() / dm.length(),
                    dp.y.atan2(dp.x) - dm.y.atan2(dm.x),
                )
            }
            ([_], [_]) => (frame.scale, frame.twist),
            _ => return false,
        };
        // The model point at the viewport centre, from a frame that shows
        // model[0] at paper[0].
        let target = ViewportFrame {
            paper_center: paper[0],
            model_target: model[0],
            scale,
            twist,
            ..frame
        }
        .paper_to_model(frame.paper_center.extend(0.0));
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) else {
            return false;
        };
        vp.view_target.x = target.x;
        vp.view_target.y = target.y;
        vp.view_center = document::types::Vector3::ZERO;
        vp.view_height = vp.height / scale;
        vp.custom_scale = scale;
        // A plan view's stored twist is the frame's twist.
        vp.twist_angle = twist;
        self.notify_viewport_changed(vp_handle);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(vp_handle, ChangeKind::Modified)]);
        true
    }

    /// Visible, supported content viewports at a sheet point, topmost first.
    /// Shared by snapping and explicit dimension object picking.
    pub fn viewport_frames_at_paper_point(
        &self,
        paper: glam::DVec3,
    ) -> Vec<crate::scene::viewport_ref::ViewportFrame> {
        if self.session.current_layout == "Model" || self.session.active_viewport.is_some() {
            return Vec::new();
        }
        self.layout_content_viewports()
            .iter()
            .rev()
            .filter_map(|&handle| {
                if !self.session.viewport_displays_content(handle)
                    || !self.viewport_displays_paper_point(handle, paper.truncate())
                {
                    return None;
                }
                self.viewport_frame(handle)
            })
            .collect()
    }

    /// Test the viewport rectangle and optional nonrectangular clip boundary.
    pub fn viewport_displays_paper_point(&self, vp_handle: Handle, paper: glam::DVec2) -> bool {
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(vp_handle) else {
            return false;
        };
        let hw = (vp.width * 0.5).abs();
        let hh = (vp.height * 0.5).abs();
        if hw < 1e-9 || hh < 1e-9 {
            return false;
        }
        if (paper.x - vp.center.x).abs() > hw || (paper.y - vp.center.y).abs() > hh {
            return false;
        }
        self.viewport_snap_clip(vp)
            .is_none_or(|clip| clip.contains_paper_point(paper))
    }

    /// Resolve the boundary once for the move or click that ranks snap candidates.
    pub fn active_viewport_snap_clip(&self) -> Option<crate::snap::ViewportSnapClip> {
        let EntityType::Viewport(vp) =
            self.session.document.get_entity(self.session.active_viewport?)?
        else {
            return None;
        };
        self.viewport_snap_clip(vp)
    }

    pub(super) fn viewport_snap_clip(
        &self,
        vp: &document::entities::Viewport,
    ) -> Option<crate::snap::ViewportSnapClip> {
        if !crate::entities::viewport::is_clipped(vp) {
            return None;
        }
        let boundary = self
            .session.document
            .get_entity(vp.clip_boundary_handle)
            .and_then(crate::entities::curve::entity_curve)
            .filter(|boundary| {
                boundary.curve.is_closed()
                    && boundary
                        .plane
                        .normal()
                        .is_some_and(|n| n[0].abs() <= 1e-9 && n[1].abs() <= 1e-9)
            });
        Some(crate::snap::ViewportSnapClip {
            center: glam::DVec3::new(vp.center.x, vp.center.y, vp.center.z),
            size: glam::DVec2::new(vp.width, vp.height),
            boundary,
        })
    }
}

/// What one zoom step does to a floating viewport's `view_height`: zooming
/// in shrinks it, so the scale rises and the model inside appears larger.
///
/// Exponential for the same reason [`crate::scene::view::camera::Camera::zoom`]
/// is. The subtraction this replaced (`1 - 0.15 * steps`) reached zero at
/// 6.67 steps and went negative past it, so from ZOOMFACTOR 360 up every
/// notch inside a viewport bottomed out on the clamp — a tenfold jump a
/// notch, and a sensitivity setting that stopped doing anything over the top
/// third of its range.
///
/// The base is 0.85 where the camera's is 0.9 only because 15% is what a
/// notch has always moved a viewport: each surface keeps the feel it has
/// rather than inheriting the other's. The clamp stays to bound what a
/// single step can do.
fn viewport_zoom_factor(steps: f64) -> f64 {
    0.85_f64.powf(steps).clamp(0.1, 10.0)
}

#[cfg(test)]
mod viewport_zoom_tests {
    use super::*;

    /// One notch, at each ZOOMFACTOR the application can hold (the step is
    /// the factor over the default 60). Every one of them has to shrink the
    /// view, and a higher setting has to shrink it further — which is exactly
    /// what stopped being true above 360 while the factor was a subtraction.
    #[test]
    fn a_notch_shrinks_the_view_further_at_every_zoom_factor() {
        let mut previous = 1.0;
        for factor in [3.0, 60.0, 100.0, 250.0, 500.0] {
            let f = viewport_zoom_factor(factor / 60.0);
            assert!(f > 0.0 && f < 1.0, "ZOOMFACTOR {factor} gave {f}");
            assert!(f < previous, "ZOOMFACTOR {factor} did not reach further");
            previous = f;
        }
    }

    /// The default notch still moves a viewport the 15% it always has.
    #[test]
    fn the_default_notch_is_what_it_always_was() {
        assert!((viewport_zoom_factor(1.0) - 0.85).abs() < 1e-12);
        // And no step at all leaves the viewport exactly where it is.
        assert_eq!(viewport_zoom_factor(0.0), 1.0);
    }

    /// In and out cancel exactly, as they now do for the model-space camera.
    #[test]
    fn a_notch_in_and_a_notch_out_cancel() {
        for factor in [3.0, 60.0, 500.0] {
            let steps = factor / 60.0;
            let round_trip = viewport_zoom_factor(steps) * viewport_zoom_factor(-steps);
            assert!(
                (round_trip - 1.0).abs() < 1e-12,
                "ZOOMFACTOR {factor}: {round_trip}"
            );
        }
    }

    /// The same thing through the viewport the user is really zooming: at the
    /// top of the range each notch keeps shrinking the view by the same
    /// ratio, instead of every notch alike bottoming out on the clamp.
    #[test]
    fn a_hard_notch_keeps_shrinking_the_active_viewport() {
        let mut scene = Scene::new();
        let mut viewport = document::entities::Viewport::new();
        viewport.center = document::types::Vector3::new(0.0, 0.0, 0.0);
        viewport.width = 100.0;
        viewport.height = 100.0;
        viewport.view_height = 200.0;
        let handle = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        scene.session.active_viewport = Some(handle);

        let view_height = |scene: &Scene| match scene.session.document.get_entity(handle) {
            Some(EntityType::Viewport(vp)) => vp.view_height,
            _ => panic!("the viewport is still there"),
        };
        let steps = 500.0 / 60.0; // one notch at ZOOMFACTOR 500
        let mut heights = vec![view_height(&scene)];
        for _ in 0..3 {
            scene.zoom_active_viewport(steps, None);
            heights.push(view_height(&scene));
        }
        for step in heights.windows(2) {
            assert!(step[1] > 0.0 && step[1] < step[0], "{heights:?}");
        }
        let first = heights[1] / heights[0];
        let last = heights[3] / heights[2];
        assert!(
            (first - last).abs() < 1e-9,
            "the notch saturated: {heights:?}"
        );
    }
}

#[cfg(test)]
mod viewport_camera_tests {
    use super::*;

    #[test]
    fn pan_and_zoom_publish_the_camera_but_keep_the_frame_until_a_resize() {
        let mut scene = Scene::new();
        let mut vp = document::entities::Viewport::new();
        vp.width = 120.0;
        vp.height = 80.0;
        vp.view_height = 40.0;
        let sibling = scene.add_entity(EntityType::Viewport(Box::new(vp.clone())));
        let h = scene.add_entity(EntityType::Viewport(Box::new(vp)));
        scene.session.active_viewport = Some(h);
        let start = scene.epochs.geometry_epoch;
        let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
        let mut other = Scene::new();
        other.bump_geometry();
        scene.pan_active_viewport(12.0, -4.0, bounds);
        let panned = scene.epochs.geometry_epoch;
        assert!(panned > start);
        assert_eq!(scene.epochs.viewport_frame_epoch(h), panned);
        assert_eq!(scene.epochs.viewport_frame_epoch(sibling), start);
        other.bump_geometry();
        scene.zoom_active_viewport(1.0, None);
        assert!(scene.epochs.geometry_epoch > panned);
        assert_eq!(scene.epochs.viewport_frame_epoch(h), scene.epochs.geometry_epoch);
        assert_eq!(scene.epochs.viewport_frame_epoch(sibling), start);
        let modified = Some(vec![(h, ChangeKind::Modified)]);
        assert_eq!(scene.replay_since(start), modified);
        assert!(scene.view_masks_only_since(start));
        assert_eq!(scene.replay_spatial_changes_since(start), Some(vec![]));
        assert_eq!(scene.replay_interaction_changes_since(start), Some(vec![]));

        scene.resize_viewport_keeping_model(h, document::types::Vector3::ZERO, 90.0, 60.0);
        assert!(!scene.view_masks_only_since(start));
        let resized = scene.epochs.geometry_epoch;
        assert_eq!(scene.epochs.viewport_frame_epoch(sibling), resized);
        assert_eq!(scene.replay_spatial_changes_since(start), modified);
        assert_eq!(scene.replay_interaction_changes_since(start), modified);

        scene.pan_active_viewport(5.0, 0.0, bounds);
        assert_eq!(scene.epochs.viewport_frame_epoch(sibling), resized);
        let last = scene.epochs.geometry_epoch;
        scene.session.active_viewport = Some(sibling);
        scene.pan_active_viewport(3.0, 0.0, bounds);
        assert_eq!(scene.epochs.viewport_frame_epoch(h), last);
        assert!(scene.epochs.viewport_frame_epoch(sibling) > last);
    }
}

#[cfg(test)]
mod frame_precision_tests {
    use super::*;

    /// A viewport at 1:10 on a sheet, looking along `direction`.
    fn viewport_looking(
        scene: &mut Scene,
        direction: document::types::Vector3,
        twist: f64,
    ) -> Handle {
        let mut viewport = document::entities::Viewport::new();
        viewport.center = document::types::Vector3::new(50.0, 50.0, 0.0);
        viewport.width = 100.0;
        viewport.height = 100.0;
        viewport.view_height = 1000.0;
        viewport.custom_scale = 0.1;
        viewport.view_direction = direction;
        viewport.twist_angle = twist;
        viewport.turn_on();
        scene.add_entity(EntityType::Viewport(Box::new(viewport)))
    }

    /// What 100 model units along `along` measure on the sheet.
    fn on_sheet(frame: &crate::scene::viewport_ref::ViewportFrame, along: glam::DVec3) -> f64 {
        (frame.model_to_paper(along * 100.0) - frame.model_to_paper(glam::DVec3::ZERO)).length()
    }

    #[test]
    fn an_oblique_viewport_measures_in_double_precision() {
        // Seen from (-1, -1, 1), 100 along X shows 100 * sqrt(2/3) long, a
        // tenth of that on the sheet. The frame took its axes and its scale
        // from the camera, which holds them in single precision: a dimension
        // drawn through the viewport came out 2e-7 of its length off, by an
        // amount that changed with the processor.
        let mut scene = Scene::new();
        let isometric = viewport_looking(
            &mut scene,
            document::types::Vector3::new(-1.0, -1.0, 1.0),
            0.0,
        );
        let frame = scene
            .viewport_frame(isometric)
            .expect("an oblique parallel view has a frame");
        assert!(!frame.is_plan());
        assert_eq!(frame.scale, 0.1, "the viewport shows 1000 units on its 100");
        let x = on_sheet(&frame, glam::DVec3::X);
        assert!(
            (x - 10.0 * (2.0f64 / 3.0).sqrt()).abs() < 1e-12,
            "100 along X measures {x} on the sheet"
        );
        let z = on_sheet(&frame, glam::DVec3::Z);
        assert!(
            (z - 10.0 * (2.0f64 / 3.0).sqrt()).abs() < 1e-12,
            "100 along Z measures {z} on the sheet"
        );
    }

    #[test]
    fn a_twisted_plan_viewport_keeps_its_lengths() {
        let mut scene = Scene::new();
        let twisted = viewport_looking(
            &mut scene,
            document::types::Vector3::new(0.0, 0.0, 1.0),
            0.5,
        );
        let frame = scene
            .viewport_frame(twisted)
            .expect("a plan view has a frame");
        assert!(frame.is_plan());
        assert_eq!(frame.scale, 0.1);
        for along in [
            glam::DVec3::X,
            glam::DVec3::Y,
            glam::DVec3::new(0.6, 0.8, 0.0),
        ] {
            let length = on_sheet(&frame, along);
            assert!(
                (length - 10.0).abs() < 1e-12,
                "100 along {along} measures {length} on the sheet"
            );
        }
    }
}

#[cfg(test)]
mod clip_tests {
    use super::*;

    #[test]
    fn concave_clip_boundary_rejects_the_notch() {
        let mut scene = Scene::new();
        let mut poly = document::entities::LwPolyline::from_points(
            [
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 5.0),
                (5.0, 5.0),
                (5.0, 10.0),
                (0.0, 10.0),
            ]
            .map(|(x, y)| document::types::Vector2::new(x, y))
            .to_vec(),
        );
        poly.is_closed = true;
        let clip = scene.add_entity(EntityType::LwPolyline(poly));
        let mut viewport = document::entities::Viewport::new();
        viewport.center = document::types::Vector3::new(5.0, 5.0, 0.0);
        viewport.width = 20.0;
        viewport.height = 20.0;
        viewport.clip_boundary_handle = clip;
        viewport.status.non_rectangular_clipping = true;
        let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        for (x, y, inside) in [
            (2.0, 2.0, true),
            (8.0, 2.0, true),
            (8.0, 8.0, false),
            (-1.0, 5.0, false),
            (5.0, 7.0, true),
        ] {
            assert_eq!(
                scene.viewport_displays_paper_point(viewport, glam::DVec2::new(x, y)),
                inside,
            );
        }
    }
}

impl Scene {
    /// Fold the active viewport's saved view onto the effective camera (the
    /// auto-fit centre for stale UTM views) and persist it into `view_target` /
    /// `view_height`. Called on entering MSPACE so pan/zoom, paper↔model and the
    /// rendered content all share one valid view — otherwise a stale `(0,0,0)`
    /// target left the camera auto-fitting to the model centre while the cursor
    /// math used the origin, and pan toggled the two (jitter).
    pub fn normalize_active_viewport_view(&mut self) {
        let Some(vp_handle) = self.session.active_viewport else {
            return;
        };
        let Some(cam) = self.camera_for_viewport(vp_handle) else {
            return;
        };
        let eff_h = cam.ortho_size() as f64 * 2.0;
        if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) {
            vp.view_target.x = cam.target.x;
            vp.view_target.y = cam.target.y;
            // A view that does not look straight down folds part of its view
            // centre into Z; without it the model moved on entering.
            vp.view_target.z = cam.target.z;
            vp.view_center.x = 0.0;
            vp.view_center.y = 0.0;
            // The camera holds its height in f32: a view that is already
            // pinned keeps its own, so a scale set exactly stays exact.
            if eff_h > 1e-9 && (eff_h - vp.view_height).abs() > 1e-6 * eff_h {
                vp.view_height = eff_h;
            }
        }
        self.notify_viewport_changed(vp_handle);
    }

    /// Give a floating viewport a new rectangle on the sheet and keep the
    /// model where it is: the scale stays, and the view's target moves with
    /// the rectangle's centre along the view's own axes, so each model point
    /// stays on the same sheet point. The target carries the move, not the
    /// view centre, because the cursor's paper-to-model mapping reads the
    /// target. A viewport with no view height frames the model by itself
    /// and only takes the rectangle. In a perspective view only the target's
    /// plane keeps its place: the camera stays centred on its target.
    pub fn resize_viewport_keeping_model(
        &mut self,
        vp_handle: Handle,
        center: document::types::Vector3,
        width: f64,
        height: f64,
    ) -> bool {
        // The sheet's right and up in model space, as `viewport_frame` maps
        // them.
        let axes = self.camera_for_viewport(vp_handle).map(|camera| {
            (
                (camera.rotation * glam::Vec3::X).as_dvec3(),
                (camera.rotation * glam::Vec3::Y).as_dvec3(),
            )
        });
        let Some(document::EntityType::Viewport(vp)) =
            self.session.document.get_entity_mut(vp_handle)
        else {
            return false;
        };
        let model_per_sheet = if vp.height > 1e-9 {
            vp.view_height / vp.height
        } else {
            0.0
        };
        if let Some((right, up)) = axes.filter(|_| model_per_sheet.abs() > 1e-12) {
            let shift = right * ((center.x - vp.center.x) * model_per_sheet)
                + up * ((center.y - vp.center.y) * model_per_sheet);
            vp.view_target.x += shift.x;
            vp.view_target.y += shift.y;
            vp.view_target.z += shift.z;
            vp.view_height = height * model_per_sheet;
        }
        vp.center = center;
        vp.width = width;
        vp.height = height;
        self.notify_viewport_changed(vp_handle);
        true
    }

    /// Fit model-space bounds into the active floating viewport without moving
    /// the surrounding paper-space camera.
    pub fn fit_active_viewport_to_bounds(&mut self, min: glam::DVec3, max: glam::DVec3) -> bool {
        self.fit_active_viewport_bounds(min, max, true)
    }

    /// Zoom Window fits edge to edge, without the extents border.
    pub(super) fn fit_active_viewport_to_window(
        &mut self,
        min: glam::DVec3,
        max: glam::DVec3,
    ) -> bool {
        self.fit_active_viewport_bounds(min, max, false)
    }

    fn fit_active_viewport_bounds(
        &mut self,
        min: glam::DVec3,
        max: glam::DVec3,
        bordered: bool,
    ) -> bool {
        let Some(viewport_handle) = self.session.active_viewport else {
            return false;
        };
        let (width, height, locked) = match self.session.document.get_entity(viewport_handle) {
            Some(document::EntityType::Viewport(viewport)) => {
                (viewport.width, viewport.height, viewport.status.locked)
            }
            _ => return false,
        };
        if locked {
            return false;
        }
        let Some(mut camera) = self.camera_for_viewport(viewport_handle) else {
            return false;
        };
        // The viewport's size on screen: its paper size over the paper
        // camera's world-per-pixel.
        let canvas_h = self.selection.borrow().view.vp_size.1;
        let paper_wpp = 2.0 * f64::from(self.view_state.camera.borrow().ortho_size()) / f64::from(canvas_h);
        let pixels = (bordered && paper_wpp.is_finite() && paper_wpp > 0.0)
            .then(|| ((width / paper_wpp) as f32, (height / paper_wpp) as f32));
        camera.fit_to_bounds_bordered(min, max, (width / height.max(1e-9)) as f32, pixels);
        let new_height = f64::from(camera.ortho_size()) * 2.0;
        self.keep_annotation_scale_for_zoom(viewport_handle, new_height);
        if let Some(document::EntityType::Viewport(viewport)) =
            self.session.document.get_entity_mut(viewport_handle)
        {
            viewport.view_target.x = camera.target.x;
            viewport.view_target.y = camera.target.y;
            viewport.view_target.z = camera.target.z;
            viewport.view_center.x = 0.0;
            viewport.view_center.y = 0.0;
            viewport.view_height = new_height;
            if viewport.view_height > 1e-9 {
                viewport.custom_scale = viewport.height / viewport.view_height;
            }
        }
        self.notify_viewport_changed(viewport_handle);
        self.epochs.camera_generation += 1;
        true
    }

    /// Publish the edit as usual, including updates to associative dimensions.
    /// Only a single, isolated camera edit can leave the world geometry intact.
    fn notify_viewport_camera_changed(&mut self, viewport: Handle) {
        // A title or a scale bar in the same edit would end what is spared
        // here and draw the model again at each step of a zoom. They follow in
        // an edit of their own, of a few lines on the sheet.
        self.view_marks.wait = true;
        self.publish_viewport_camera(viewport);
        self.view_marks.wait = false;
        let followed = self.refresh_view_marks(&[(viewport, ChangeKind::Modified)]);
        if !followed.is_empty() {
            self.bump_entities(&followed);
        }
    }

    fn publish_viewport_camera(&mut self, viewport: Handle) {
        let previous = self.epochs.geometry_epoch;
        self.notify_viewport_changed(viewport);
        let epoch = self.epochs.geometry_epoch;
        // Epochs are process-wide. Other documents may have taken numbers
        // in between, so count this drawing's journal entries instead.
        let mut recent = self.tessellation.geometry_deltas.get_mut().iter_mut().rev();
        let Some(delta) = recent.next() else {
            return;
        };
        if epoch <= previous
            || delta.epoch != epoch
            || recent.next().is_some_and(|prior| prior.epoch > previous)
            || delta.full
            || delta.changes.as_slice() != [(viewport, ChangeKind::Modified)]
        {
            return;
        }
        delta.viewport_camera_only = true;
        self.epochs.record_viewport_motion(previous, viewport);

        // Advance only current, camera-independent caches. Projected data
        // still expires. Wire sets also have to match their exact style,
        // scale and visibility keys before a view can use them again.
        let carry = |stamp: &mut u64| {
            if *stamp == previous {
                *stamp = epoch;
            }
        };
        // An inactive view may miss more camera moves than the journal can
        // hold. Its current world-space wires are still valid under their
        // exact view key, just as on a view_masks_only_since hit. Never
        // advance a set that still has real edits to replay.
        for set in self.tessellation.resident_wire_sets.get_mut().values_mut() {
            carry(&mut set.epoch);
        }
        if let Some((stamp, _)) = self.raster_refresh.raster_sources.get_mut() {
            carry(stamp);
        }
        let caches = &mut self.caches;
        for (stamp, _, _) in caches.paper_sheet_cache.get_mut().values_mut() {
            carry(stamp);
        }
        for (stamp, _, _, _) in caches.interaction_index_cache.get_mut() {
            carry(stamp);
        }
        if let Some((stamp, _)) = caches.viewport_style_override_cache.get_mut() {
            carry(stamp);
        }
        if let Some((stamp, _, _)) = caches.view_rep_reference_cache.get_mut() {
            carry(stamp);
        }
    }

    /// Pan the active viewport's model-space view by `(screen_dx, screen_dy)` pixels.
    /// The delta is converted to model-space units using the camera and viewport scale.
    /// No-op when there is no active viewport.
    pub fn pan_active_viewport(&mut self, screen_dx: f32, screen_dy: f32, bounds: iced::Rectangle) {
        let vp_handle = match self.session.active_viewport {
            Some(h) => h,
            None => return,
        };
        // Use the viewport's own camera for the pan axes (matches 3-D view orientation).
        let vp_cam = match self.camera_for_viewport(vp_handle) {
            Some(c) => c,
            None => return,
        };

        // Read viewport dims (immutable borrow ends here).
        let (view_height, vp_height, locked) = match self.session.document.get_entity(vp_handle) {
            Some(document::EntityType::Viewport(vp)) => {
                (vp.view_height as f32, vp.height as f32, vp.status.locked)
            }
            _ => return,
        };
        if locked {
            return;
        }

        // Correct pan speed: how many model units correspond to one screen pixel.
        //
        // The paper camera's ortho_size() gives the visible paper-space half-height
        // (in paper mm). One screen pixel = 2*half_h / canvas_height paper mm.
        // Inside the viewport, one paper mm = view_height / vp_height model units.
        // Together: model_per_pixel = (2*half_h / canvas_height) * (view_height / vp_height)
        let paper_half_h = self.view_state.camera.borrow().ortho_size();
        let speed = if bounds.height > 0.0 && paper_half_h > 1e-6 && vp_height > 1e-6 {
            (2.0 * paper_half_h / bounds.height) * (view_height / vp_height)
        } else {
            vp_cam.distance * 0.001
        };

        let cam_right = vp_cam.rotation * glam::Vec3::X;
        let cam_up = vp_cam.rotation * glam::Vec3::Y;
        let model_delta = -(cam_right * screen_dx * speed) + (cam_up * screen_dy * speed);

        if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) {
            vp.view_target.x += model_delta.x as f64;
            vp.view_target.y += model_delta.y as f64;
            vp.view_target.z += model_delta.z as f64;
        }
        self.notify_viewport_camera_changed(vp_handle);
    }

    /// Zoom the active viewport's model-space view by `steps` notches.
    /// Positive = zoom in (increase detail), negative = zoom out.
    /// `cursor_paper`: optional paper-space XY of the cursor; when supplied the
    /// model point under the cursor is kept stationary (AutoCAD-style zoom).
    /// No-op when there is no active viewport.
    pub fn zoom_active_viewport(&mut self, steps: f32, cursor_paper: Option<glam::Vec2>) {
        self.scale_active_viewport(viewport_zoom_factor(steps as f64), cursor_paper);
    }

    pub(super) fn scale_active_viewport(&mut self, factor: f64, cursor_paper: Option<glam::Vec2>) {
        let Some(handle) = self.session.active_viewport else {
            return;
        };
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) else {
            return;
        };
        if vp.status.locked || !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let old_scale = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        let new_height = (vp.view_height * factor).max(1e-6);
        self.keep_annotation_scale_for_zoom(handle, new_height);
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) else {
            return;
        };
        vp.view_height = new_height;
        vp.custom_scale = vp.height / vp.view_height;

        if let Some(cursor) = cursor_paper {
            if old_scale > 0.0 && vp.custom_scale > 0.0 {
                // Rotate only the change in cursor offset into model space. Subtracting
                // two absolute positions in f32 loses small moves on survey drawings.
                let offset = cursor.as_dvec2() - glam::DVec2::new(vp.center.x, vp.center.y);
                let rotation = Self::view_rotation64(vp.view_direction, vp.twist_angle);
                let delta =
                    rotation * offset.extend(0.0) * (old_scale.recip() - vp.custom_scale.recip());
                vp.view_target.x += delta.x;
                vp.view_target.y += delta.y;
                vp.view_target.z += delta.z;
            }
        }
        self.notify_viewport_camera_changed(handle);
    }

    /// Orbit the active viewport's view direction by the given screen-pixel delta.
    /// No-op when there is no active viewport or it is locked.
    pub fn orbit_active_viewport(&mut self, delta_x: f32, delta_y: f32) {
        let vp_handle = match self.session.active_viewport {
            Some(h) => h,
            None => return,
        };
        let mut cam = match self.camera_for_viewport(vp_handle) {
            Some(c) => c,
            None => return,
        };
        // Floating viewport orbits about its own target (no selection pivot).
        cam.orbit(delta_x, delta_y, None);
        // yaw_pitch_to_quat(y,p)*Z = (cos(p)*sin(y), -cos(p)*cos(y), sin(p))
        // `camera_for_viewport` reconstructs the rotation so that
        // `rotation * Z == view_direction` exactly (its `yaw = atan2(x, -y)`
        // cancels the sign). Store `eye` directly so the orbit round-trips —
        // negating Y here made each drag step read back a Y-mirrored camera,
        // flipping the model between a rotation and its opposite every frame.
        let eye = cam.rotation * glam::Vec3::Z;
        if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) {
            if vp.status.locked {
                return;
            }
            vp.view_direction.x = eye.x as f64;
            vp.view_direction.y = eye.y as f64;
            vp.view_direction.z = eye.z as f64;
        }
    }

    /// Snap the active viewport's view direction to `eye_dir` (unit
    /// vector from target toward camera). Twist angle is left at its
    /// current value so the up-sense is preserved across successive
    /// snaps. No-op when there is no active viewport or it is locked.
    pub fn snap_active_viewport_to_direction(&mut self, eye_dir: glam::Vec3, ucs: glam::Mat4) {
        let vp_handle = match self.session.active_viewport {
            Some(h) => h,
            None => return,
        };
        // Build the full UCS-aligned orientation exactly as the model snap does
        // (snap_to_direction picks the in-plane roll from the UCS axes), seeded
        // from the viewport's current camera so the "best up" stays stable, then
        // decode it back to the stored (view_direction, twist_angle). Writing
        // only view_direction loses the roll and the rebuilt camera snaps to
        // WCS-up instead of the UCS the clicked cube was drawn in.
        let mut tmp = self.camera_for_viewport(vp_handle).unwrap_or_default();
        tmp.snap_to_direction(eye_dir, ucs);
        let dir = (tmp.rotation * glam::Vec3::Z).normalize_or(glam::Vec3::Z);
        let desired_up = (tmp.rotation * glam::Vec3::Y).normalize_or(glam::Vec3::Y);

        // camera_from_view rebuilds the rotation with its OWN yaw convention
        // (atan2(x, -y)) and applies roll = -twist, which is *not* the camera's
        // internal yaw/roll convention — so `-tmp.roll()` does not round-trip.
        // Instead reproduce the decoder's zero-twist basis here, then measure
        // the signed roll about the view axis that carries its up onto the
        // desired UCS up. Store twist = -roll (the decoder negates it back).
        let pitch = dir.z.clamp(-1.0, 1.0).asin();
        let yaw = if dir.x.abs() < 1e-6 && dir.y.abs() < 1e-6 {
            0.0
        } else {
            dir.x.atan2(-dir.y)
        };
        let up0 = (view::camera::yaw_pitch_to_quat(yaw, pitch, 0.0) * glam::Vec3::Y)
            .normalize_or(glam::Vec3::Y);
        let roll = up0.cross(desired_up).dot(dir).atan2(up0.dot(desired_up));
        let twist = -roll as f64;
        if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) {
            if vp.status.locked {
                return;
            }
            vp.view_direction.x = dir.x as f64;
            vp.view_direction.y = dir.y as f64;
            vp.view_direction.z = dir.z as f64;
            vp.twist_angle = twist;
        }
        self.notify_viewport_changed(vp_handle);
    }

    /// Mutate the active viewport's camera through a closure, then re-encode the
    /// result to the stored `(view_direction, twist_angle)` — the same decode
    /// the ViewCube snap uses. Lets the home / roll / nudge controls drive a
    /// floating viewport just like the model camera. Returns `false` if there is
    /// no active (unlocked) viewport.
    pub fn mutate_active_viewport_camera(
        &mut self,
        f: impl FnOnce(&mut view::camera::Camera),
    ) -> bool {
        let Some(vp_handle) = self.session.active_viewport else {
            return false;
        };
        let mut tmp = self.camera_for_viewport(vp_handle).unwrap_or_default();
        f(&mut tmp);
        let dir = (tmp.rotation * glam::Vec3::Z).normalize_or(glam::Vec3::Z);
        let desired_up = (tmp.rotation * glam::Vec3::Y).normalize_or(glam::Vec3::Y);
        let pitch = dir.z.clamp(-1.0, 1.0).asin();
        let yaw = if dir.x.abs() < 1e-6 && dir.y.abs() < 1e-6 {
            0.0
        } else {
            dir.x.atan2(-dir.y)
        };
        let up0 = (view::camera::yaw_pitch_to_quat(yaw, pitch, 0.0) * glam::Vec3::Y)
            .normalize_or(glam::Vec3::Y);
        let roll = up0.cross(desired_up).dot(dir).atan2(up0.dot(desired_up));
        let twist = -roll as f64;
        let mut changed = false;
        if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(vp_handle) {
            if vp.status.locked {
                return false;
            }
            vp.view_direction.x = dir.x as f64;
            vp.view_direction.y = dir.y as f64;
            vp.view_direction.z = dir.z as f64;
            vp.twist_angle = twist;
            vp.status.perspective = tmp.projection == view::camera::Projection::Perspective;
            vp.lens_length = tmp.lens as f64;
            changed = true;
        }
        if changed {
            self.notify_viewport_changed(vp_handle);
        }
        changed
    }

    /// Visual style of the active Model tile (for the render-mode picker).
    pub fn active_model_tile_render_mode(&self) -> document::entities::ViewportRenderMode {
        let tiles = self.view_state.model_tiles.borrow();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        tiles
            .get(active)
            .map(|t| t.render_mode)
            .unwrap_or(document::entities::ViewportRenderMode::Wireframe2D)
    }

    /// Set only the active Model tile's render mode. Other tiles keep theirs.
    pub fn set_active_model_tile_render_mode(&self, mode: document::entities::ViewportRenderMode) {
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        if let Some(t) = tiles.get_mut(active) {
            t.render_mode = mode;
        }
    }

    /// Current gaze direction (canonical +Z eye dir, world space) of whichever
    /// camera owns the ViewCube — the active floating viewport in MSPACE, else
    /// the main camera. Used by the ViewCube "already there → flip to opposite"
    /// check, which must test the camera the cube actually reflects (the paper
    /// camera always looks straight down, so testing it flipped every snap).
    pub fn active_gaze_dir(&self) -> glam::Vec3 {
        if let Some(h) = self.session.active_viewport {
            if let Some(cam) = self.camera_for_viewport(h) {
                return cam.rotation * glam::Vec3::Z;
            }
        }
        self.view_state.camera.borrow().rotation * glam::Vec3::Z
    }

    pub fn active_camera_rotation(&self) -> glam::Quat {
        if let Some(handle) = self.session.active_viewport {
            if let Some(camera) = self.camera_for_viewport(handle) {
                return camera.rotation;
            }
        }
        self.view_state.camera.borrow().rotation
    }

    /// Camera owning navigation, including an entered paper-space viewport.
    pub fn navigation_camera(&self) -> view::camera::Camera {
        self.session.active_viewport
            .and_then(|h| self.camera_for_viewport(h))
            .unwrap_or_else(|| self.view_state.camera.borrow().clone())
    }

    /// The viewports the status-bar lock acts on: the one entered, else the
    /// selected viewports of the current layout.
    pub fn lockable_viewports(&self) -> Vec<Handle> {
        if self.session.current_layout == "Model" {
            return Vec::new();
        }
        let is_viewport = |handle: &Handle| {
            matches!(
                self.session.document.get_entity(*handle),
                Some(document::EntityType::Viewport(vp))
                    if !Self::is_sheet_viewport(&self.session.document, vp)
            )
        };
        match self.session.active_viewport.filter(is_viewport) {
            Some(active) => vec![active],
            None => self.session.selection_set.selected.iter().copied().filter(is_viewport).collect(),
        }
    }

    /// Display lock of [`Self::lockable_viewports`]: `Some(true)` when all
    /// are locked, `None` when there is no viewport to lock.
    pub fn viewports_display_locked(&self) -> Option<bool> {
        let handles = self.lockable_viewports();
        (!handles.is_empty()).then(|| {
            handles.iter().all(|handle| {
                matches!(
                    self.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(vp)) if vp.status.locked
                )
            })
        })
    }

    /// Commit an externally navigated camera through the same floating-view
    /// encoding as the ViewCube. Camera coordinates already include view_center.
    pub fn apply_navigation_camera(&mut self, camera: view::camera::Camera) -> bool {
        if self.session.navigation_locked() {
            return false;
        }
        if let Some(handle) = self.session.active_viewport {
            if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) {
                vp.view_target.x = camera.target.x;
                vp.view_target.y = camera.target.y;
                vp.view_target.z = camera.target.z;
                vp.view_center.x = 0.;
                vp.view_center.y = 0.;
                vp.view_height = camera.ortho_size() as f64 * 2.;
                vp.custom_scale = vp.height / vp.view_height;
            }
            // Notify associations only after all camera fields are persisted.
            if !self.mutate_active_viewport_camera(|c| *c = camera.clone()) {
                return false;
            }
        } else {
            *self.view_state.camera.borrow_mut() = camera;
        }
        self.epochs.camera_generation += 1;
        true
    }

    pub fn active_camera_projection(&self) -> view::camera::Projection {
        if let Some(handle) = self.session.active_viewport {
            if let Some(camera) = self.camera_for_viewport(handle) {
                return camera.projection;
            }
        }
        self.view_state.camera.borrow().projection
    }

    /// View-rotation matrix for the active viewport (MSPACE), or the
    /// paper-space camera's matrix when not in MSPACE.
    /// Used by ViewCube hit-testing so clicks map to the correct camera.
    pub fn active_view_rotation_mat(&self) -> glam::Mat4 {
        // Must match exactly what the drawn cube uses (see ViewportData's
        // `cam_rotation`): the active context's camera composed with the
        // ViewCube UCS. Inside a floating viewport that's the viewport's own
        // camera; the UCS factor applies in both cases.
        if let Some(h) = self.session.active_viewport {
            if let Some(cam) = self.camera_for_viewport(h) {
                return cam.view_rotation_mat() * self.cube_mat();
            }
        }
        self.view_state.camera.borrow().view_rotation_mat() * self.cube_mat()
    }

    /// The rotation the ViewCube composes with the camera: that of the UCS, or
    /// none while NAVVCUBEORIENT keeps the cube to the world. Render, hit-test,
    /// and click-snap all go through this so they stay in lock-step.
    pub fn cube_mat(&self) -> glam::Mat4 {
        if self.view_state.viewcube_on_world.get() {
            glam::Mat4::IDENTITY
        } else {
            self.viewcube_ucs_mat()
        }
    }

    /// The UCS→world rotation of the active UCS in model space, identity
    /// everywhere else.
    pub fn viewcube_ucs_mat(&self) -> glam::Mat4 {
        // UCS applies in model space and inside a floating viewport (MSPACE);
        // plain paper space stays WCS.
        if self.session.current_layout == "Model" || self.session.active_viewport.is_some() {
            self.view_state.viewcube_ucs
        } else {
            glam::Mat4::IDENTITY
        }
    }

    /// Return the handle of the user viewport whose *visible* on-screen
    /// region (clamped to the canvas and VPCLIP) contains the screen point.
    /// Viewport activation goes through this so a click only enters a viewport
    /// when it lands on the part the user can actually see — clicking the empty
    /// area beside a viewport that runs off-screen no longer matches its full
    /// (partly off-canvas) paper rect and switches to it by mistake.
    pub fn viewport_at_screen_point(&self, px: f32, py: f32, canvas: (f32, f32)) -> Option<Handle> {
        let (_, _, handles) = self.paper_viewport_handles();
        handles
            .iter()
            .filter_map(|handle| {
                let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(*handle) else {
                    return None;
                };
                if !vp.is_on() {
                    return None;
                }
                let rect = self.viewport_screen_rect(vp.common.handle, canvas)?;
                let x0 = rect.x.max(0.0);
                let y0 = rect.y.max(0.0);
                let x1 = (rect.x + rect.width).min(canvas.0);
                let y1 = (rect.y + rect.height).min(canvas.1);
                if x1 <= x0 || y1 <= y0 {
                    return None; // fully off-canvas → nothing to click
                }
                if !(x0..=x1).contains(&px) || !(y0..=y1).contains(&py) {
                    return None;
                }
                // Only tessellate a clip boundary after the cheap rectangle test.
                if crate::entities::viewport::is_clipped(vp)
                    && !self.viewport_screen_region(*handle, canvas)?.contains(iced::Point::new(px, py))
                {
                    return None;
                }
                Some((vp.common.handle, (x1 - x0) * (y1 - y0)))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(h, _)| h)
    }

    /// Content (floating) viewports of the current paper layout, in draw order
    /// (the last entry draws on top). Empty in the Model layout.
    pub fn layout_content_viewports(&self) -> Arc<Vec<Handle>> {
        if self.session.current_layout == "Model" {
            return Arc::new(Vec::new());
        }
        let (_, _, handles) = self.paper_viewport_handles();
        handles
    }

    /// Return the handle of the first active user viewport in the current layout,
    /// or `None` if there are none.  Used by the MS command.
    pub fn first_user_viewport(&self) -> Option<Handle> {
        let (_, _, handles) = self.paper_viewport_handles();
        handles.iter().find_map(|handle| {
            let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(*handle) else {
                return None;
            };
            if vp.is_on() {
                Some(vp.common.handle)
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod viewport_region_tests {
    use super::ViewportScreenRegion;
    use iced::{Point, Rectangle};

    #[test]
    fn cursor_and_strokes_respect_a_concave_viewport() {
        let region = ViewportScreenRegion {
            rect: Rectangle::new(Point::new(10., 20.), iced::Size::new(60., 40.)),
            outline: vec![
                [10., 20.], [30., 20.], [30., 40.], [50., 40.],
                [50., 20.], [70., 20.], [70., 60.], [10., 60.],
            ],
        };
        assert!(!region.contains(Point::new(40., 25.)));
        assert!(region.contains(Point::new(40., 50.)));
        assert!(region.fits_outline(Point::new(25., 35.), 4.));
        assert!(!region.fits_outline(Point::new(29., 35.), 4.));
        let mut spans = Vec::new();
        region.stroke_segments(Point::new(0., 30.), Point::new(80., 30.), |a, b| {
            spans.push((a.x, b.x))
        });
        assert_eq!(spans, [(10., 30.), (50., 70.)]);
    }
}
