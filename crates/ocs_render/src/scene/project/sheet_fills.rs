//! The fills, masks and pictures of the model as a viewport of a sheet shows
//! them.

use super::*;

/// A viewport's view of the model's fills and its place on the sheet.
struct FillView {
    /// The left, bottom, right and top edge on the sheet.
    rect: [f32; 4],
    center: document::types::Vector3,
    scale: f64,
    /// The point the view looks at.
    target: glam::DVec3,
    right: glam::DVec3,
    up: glam::DVec3,
    /// Towards the eye.
    forward: glam::DVec3,
    perspective: bool,
    camera_distance: f64,
    /// The depth from which on a thing is past the eye.
    nearest: f64,
    /// What faces hide in a shaded view.
    hiding: Option<Hiding>,
    /// The outline of a viewport that is not a rectangle, which cuts its
    /// fills, masks and pictures as it cuts its lines.
    outline: Option<std::sync::Arc<[[f32; 2]]>>,
}

impl FillView {
    fn project(&self, point: [f64; 3]) -> Option<[f32; 2]> {
        let delta = glam::DVec3::from(point) - self.target;
        let u = delta.dot(self.right);
        let v = delta.dot(self.up);
        let factor = if self.perspective {
            let depth = self.camera_distance - delta.dot(self.forward);
            if depth <= 0.001 {
                return None;
            }
            self.camera_distance / depth
        } else {
            1.0
        };
        Some([
            (self.center.x + u * factor * self.scale) as f32,
            (self.center.y + v * factor * self.scale) as f32,
        ])
    }

    fn with_depth(&self, at: &[f64; 3]) -> (glam::DVec3, f64) {
        let at = glam::DVec3::from(*at);
        (at, (at - self.target).dot(self.forward))
    }

    /// Of a ring that goes past the eye, the part before it.
    fn in_sight(&self, ring: Vec<[f64; 3]>) -> Vec<[f64; 3]> {
        let placed: Vec<_> = ring.iter().map(|at| self.with_depth(at)).collect();
        if !self.perspective || placed.iter().all(|(_, depth)| *depth <= self.nearest) {
            return ring;
        }
        let cut = clip_polygon_to_depth(&placed, f64::NEG_INFINITY, self.nearest);
        cut.into_iter().map(Into::into).collect()
    }

    /// A picture on the sheet, or None when the view does not show it.
    fn picture(&self, mut plot: PlotImage) -> Option<PlotImage> {
        let [xmin, ymin, xmax, ymax] = self.rect;
        // The outline of a block cuts straight down: seen at an angle, it
        // is where it meets the plane of the picture. Where that has no
        // place on the sheet (the picture stands upright, or the outline
        // goes past the eye) the picture itself is cut.
        for outline in std::mem::take(&mut plot.clips) {
            let on_sheet = |point| self.project(point).map(|at| at.map(f64::from));
            let placed = plot.image.outline_on_plane(&outline);
            match placed.and_then(|ring| ring.into_iter().map(on_sheet).collect()) {
                Some(ring) => plot.clips.push(ring),
                None => plot.image.cut_by(&outline),
            }
        }
        if plot.image.verts.is_empty() {
            return None;
        }
        let mut valid = true;
        let mut project_point = |high: &mut [f32; 3], low: &mut [f32; 3]| {
            let point = std::array::from_fn(|i| high[i] as f64 + low[i] as f64);
            if let Some([x, y]) = self.project(point) {
                *high = [x, y, 0.0];
                *low = [0.0; 3];
            } else {
                valid = false;
            }
        };
        for (high, low) in plot
            .image
            .corners
            .iter_mut()
            .zip(&mut plot.image.corners_low)
        {
            project_point(high, low);
        }
        for vertex in &mut plot.image.verts {
            project_point(&mut vertex.pos, &mut vertex.pos_low);
        }
        if !valid {
            return None;
        }
        if [(0, xmin, xmax), (1, ymin, ymax)]
            .iter()
            .any(|&(axis, min, max)| {
                plot.image.verts.iter().all(|v| v.pos[axis] < min)
                    || plot.image.verts.iter().all(|v| v.pos[axis] > max)
            })
        {
            return None;
        }
        Some(plot)
    }

    /// The strokes of a pattern fill on the sheet as one wire.
    fn pattern_wire(&self, hatch: &HatchModel) -> Option<WireModel> {
        let mut points = Vec::new();
        let mut aabb = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        let strokes = hatch.pattern_strokes_in_space().into_iter();
        let strokes = strokes.flat_map(|stroke| match &self.hiding {
            Some(hiding) => hiding.line_parts(stroke),
            None => vec![stroke],
        });
        for mut stroke in strokes {
            let ends = [self.with_depth(&stroke[0]), self.with_depth(&stroke[1])];
            if self.perspective && ends.iter().any(|(_, depth)| *depth > self.nearest) {
                let cut = clip_polyline_to_depth(&ends, f64::NEG_INFINITY, self.nearest);
                let [a, b] = cut[..] else {
                    continue;
                };
                stroke = [a.into(), b.into()];
            }
            let [a, b] = stroke;
            let (Some(a), Some(b)) = (self.project(a), self.project(b)) else {
                continue;
            };
            let Some((ax, ay, bx, by)) = cs_clip(a, b, self.rect) else {
                continue;
            };
            if !points.is_empty() {
                points.push([f32::NAN, f32::NAN, f32::NAN]);
            }
            points.push([ax, ay, self.center.z as f32]);
            points.push([bx, by, self.center.z as f32]);
            aabb[0] = aabb[0].min(ax).min(bx);
            aabb[1] = aabb[1].min(ay).min(by);
            aabb[2] = aabb[2].max(ax).max(bx);
            aabb[3] = aabb[3].max(ay).max(by);
        }
        if points.is_empty() {
            return None;
        }
        let mut wire = WireModel::solid(
            hatch
                .entity
                .map(|handle| handle.value().to_string())
                .unwrap_or_else(|| "viewport_hatch_pattern".to_string()),
            points,
            hatch.color,
            false,
        );
        wire.set_effective_layer(hatch.effective_layer.clone());
        wire.aci = hatch.aci;
        wire.line_weight_px = hatch.line_weight_px;
        wire.aabb = aabb;
        wire.plot_clip = self
            .outline
            .as_deref()
            .map(|ring| ring.iter().map(|at| at.map(f64::from)).collect());
        Some(wire)
    }

    /// A solid or gradient fill, or a mask, as far as the view shows it.
    fn fill(&self, fill: HatchModel) -> Option<HatchModel> {
        let before = self
            .hiding
            .as_ref()
            .map_or_else(Vec::new, |hiding| hiding.before_fill(&fill));
        let clip = SheetClip { rect: self.rect, outline: self.outline.as_deref() };
        project_plot_fill(
            fill,
            &|point| self.project(point),
            &|ring| self.in_sight(ring),
            &clip,
            &before,
        )
    }
}

impl Scene {
    /// The fills of the model as each of `viewports` shows them, or the Model tab
    /// as its camera `tab` does.
    pub(super) fn content_fills(
        &self,
        viewports: &[&document::entities::Viewport],
        tab: Option<&view::camera::Camera>,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> PlotFills {
        use model::hatch_model::HatchPattern;

        let model_block = self.model_space_block_handle();
        let mut pattern_wires = Vec::new();
        let mut projected_hatches = Vec::new();
        let mut projected_wipeouts = Vec::new();
        let mut projected_images = Vec::new();

        for &viewport in viewports {
            let camera = tab.cloned();
            let Some(camera) = camera.or_else(|| self.camera_for_viewport(viewport.common.handle))
            else {
                continue;
            };
            let mode = render_mode_override.unwrap_or(viewport_plot_mode(viewport));
            let flags = view::render::render_mode_flags(mode);
            let view = self.fill_view(viewport, &camera, tab.is_some(), mode);
            let frozen: rustc_hash::FxHashSet<Handle> =
                viewport.frozen_layers.iter().copied().collect();
            let [xmin, ymin, xmax, ymax] = view.rect;
            // The Model tab has no edges to cut at.
            let mut viewport_clips = match tab {
                Some(_) => Vec::new(),
                None => vec![vec![
                    [xmin as f64, ymin as f64],
                    [xmax as f64, ymin as f64],
                    [xmax as f64, ymax as f64],
                    [xmin as f64, ymax as f64],
                ]],
            };
            if let Some(outline) = &view.outline {
                viewport_clips.push(
                    outline
                        .iter()
                        .map(|p| [p[0] as f64, p[1] as f64])
                        .collect(),
                );
            }
            let images = match tab {
                Some(_) => self.paper_plot_images(),
                None => self.placed_images(
                    model_block,
                    Some(&frozen),
                    self.viewport_scale_handle(viewport.common.handle),
                    self.annotation_all_visible(),
                    Some(viewport.common.handle),
                    true,
                ),
            };
            let images = images.into_iter().filter_map(|mut plot| match &view.hiding {
                Some(hiding) => hiding.cut_image(&mut plot.image).then_some(plot),
                None => Some(plot),
            });
            for plot in images {
                let Some(mut plot) = view.picture(plot) else {
                    continue;
                };
                plot.clips.extend(viewport_clips.iter().cloned());
                projected_images.push(plot);
            }
            let hatches = match tab {
                Some(_) => Arc::unwrap_or_clone(self.paper_plot_hatches()),
                None => self.plot_hatches_for_block(
                    model_block,
                    Some(&frozen),
                    self.viewport_scale_handle(viewport.common.handle),
                    self.annotation_all_visible(),
                    Some(viewport.common.handle),
                ),
            };
            for hatch in hatches {
                if matches!(&hatch.pattern, HatchPattern::Pattern(_)) {
                    if let Some(wire) = view.pattern_wire(&hatch) {
                        pattern_wires.push((wire, hatch.draw_depth));
                    }
                    continue;
                }
                // Hidden draws no solid and no gradient fills, as on the screen.
                if flags.hidden_line {
                    continue;
                }
                projected_hatches.extend(view.fill(hatch));
            }

            let wipeouts = match tab {
                Some(_) => Arc::unwrap_or_clone(self.paper_plot_wipeouts()),
                None => self.plot_wipeouts_for_block(
                    model_block,
                    Some(&frozen),
                    self.viewport_scale_handle(viewport.common.handle),
                    self.annotation_all_visible(),
                ),
            };
            projected_wipeouts.extend(wipeouts.into_iter().filter_map(|wipeout| view.fill(wipeout)));
        }

        (
            pattern_wires,
            projected_hatches,
            projected_wipeouts,
            projected_images,
        )
    }

    fn fill_view(
        &self,
        viewport: &document::entities::Viewport,
        camera: &view::camera::Camera,
        on_tab: bool,
        mode: document::entities::ViewportRenderMode,
    ) -> FillView {
        let view_height = (camera.ortho_size() * 2.0) as f64;
        let viewport_scale = if !on_tab && view_height > 1e-9 {
            viewport.height / view_height
        } else {
            1.0
        };
        let center_x = viewport.center.x;
        let center_y = viewport.center.y;
        let half_w = viewport.width * 0.5;
        let half_h = viewport.height * 0.5;
        let (xmin, ymin, xmax, ymax) = (
            (center_x - half_w) as f32,
            (center_y - half_h) as f32,
            (center_x + half_w) as f32,
            (center_y + half_h) as f32,
        );
        let perspective = viewport.status.perspective && viewport.lens_length > 1.0;
        let camera_distance = if perspective {
            (viewport.view_height * viewport.lens_length / 24.0).max(0.001)
        } else {
            0.0
        };
        let flags = view::render::render_mode_flags(mode);
        let hiding = flags.mesh_fill.then(|| {
            let through = (!on_tab).then_some(viewport.common.handle);
            let sight = sight_of(viewport, camera, viewport_scale, on_tab);
            let wires = self.wires_in_view(camera, through, true);
            let meshes = self.meshes_in_view(viewport, camera, through);
            self.hiding_in(sight, &meshes, &wires, Some(mode))
        });
        let hiding = hiding.flatten();
        let outline = crate::entities::viewport::is_clipped(viewport)
            .then(|| {
                self.clip_boundary_polygon(viewport.clip_boundary_handle, viewport.center.z as f32)
            })
            .filter(|ring| ring.len() >= 3)
            .map(|ring| {
                ring.into_iter()
                    .map(|[x, y, _]| [x, y])
                    .collect::<std::sync::Arc<[[f32; 2]]>>()
            });
        FillView {
            rect: [xmin, ymin, xmax, ymax],
            center: viewport.center,
            scale: viewport_scale,
            target: camera.target,
            right: (camera.rotation * glam::Vec3::X).as_dvec3(),
            up: (camera.rotation * glam::Vec3::Y).as_dvec3(),
            forward: (camera.rotation * glam::Vec3::Z).as_dvec3(),
            perspective,
            camera_distance,
            nearest: camera_distance * (1.0 - NEAREST_IN_SIGHT),
            hiding,
            outline,
        }
    }
}
