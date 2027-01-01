//! Part of a view alone, for a plot that draws the rest of it as lines: the
//! points of its clouds, which have no lines.

use super::*;
use document::entities::ViewportRenderMode;

/// A view of the model in a plot: a viewport of the sheet, or the Model tab.
pub struct PlottedView {
    /// Null for the Model tab.
    pub viewport: Handle,
    pub camera: crate::scene::view::camera::Camera,
    /// The style it plots in, which may not be the one on the screen.
    pub mode: ViewportRenderMode,
}

/// What of a view [`Scene::plotted_view_part`] draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewPart {
    /// The points in sight: those behind a face or a picture are left out.
    Points,
    /// The 3D faces, with those of the solids or without them.
    Faces { solids: bool },
}

impl ViewportData {
    /// Leaves out everything the view draws but its clouds and its background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn drop_objects(&mut self) {
        let wires: Arc<Vec<WireModel>> = Arc::default();
        self.wires = Arc::downgrade(&wires);
        self._wires_copy = Some(wires);
        self.wire_content_id = 0;
        self.wire_patch = None;
        self.arena_base = None;
        self.points = Arc::default();
        self.face3d_wires = Arc::default();
        self.text_verts = Arc::default();
        self.annotation_context_wires = Arc::default();
        self.selected_annotation_context_wires = Arc::default();
        self.preview_wires = Arc::default();
        self.preview_hatches = Arc::default();
        self.selection_hatches = Arc::default();
        self.halo_wires = Arc::default();
        self.preview_text_verts = Arc::default();
        self.hatches = Arc::default();
        self.wipeout_hatches = Arc::default();
        self.images = Arc::default();
        self.meshes = Arc::default();
    }
}

impl Scene {
    /// The viewports of the sheet that a plot draws as lines, all but `skip`, each
    /// in the style it plots in and with its rectangle `[min_x, min_y, max_x, max_y]`.
    pub fn viewports_plotted_as_lines(
        &self,
        mode: Option<ViewportRenderMode>,
        skip: &[Handle],
    ) -> Vec<(PlottedView, [f64; 4])> {
        let mut out = Vec::new();
        if self.session.current_layout == "Model" || !self.has_point_cloud_definition() {
            return out;
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, handles) = self.paper_viewport_handles();
        for handle in handles
            .iter()
            .copied()
            .filter(|handle| !skip.contains(handle))
        {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle)
            else {
                continue;
            };
            if viewport.common.owner_handle != paper_block || !viewport.is_on() {
                continue;
            }
            let mode = mode.unwrap_or(crate::scene::viewport_plot_mode(viewport));
            let (cx, cy) = (viewport.center.x, viewport.center.y);
            let (half_w, half_h) = (viewport.width * 0.5, viewport.height * 0.5);
            if let Some(camera) = self.camera_for_viewport(handle) {
                let view = PlottedView {
                    viewport: handle,
                    camera,
                    mode,
                };
                out.push((view, [cx - half_w, cy - half_h, cx + half_w, cy + half_h]));
            }
        }
        out
    }

    /// Part of a view for the GPU to draw alone, on nothing. The whole view fills
    /// `full`, in pixels from the corner of the picture, of `size`. `None` when the
    /// view has nothing of it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn plotted_view_part(
        &self,
        view: &PlottedView,
        part: ViewPart,
        full: Rectangle,
        size: [u32; 2],
    ) -> Option<Primitive> {
        let flags = render_mode_flags(view.mode);
        let some = match part {
            ViewPart::Points => view.mode != ViewportRenderMode::Wireframe2D,
            ViewPart::Faces { .. } => flags.face3d_fill,
        };
        if !some || !self.has_point_cloud_definition() {
            return None;
        }
        let tiles = self.view_state.model_tiles.borrow().len();
        let active = self
            .view_state
            .active_model_tile
            .get()
            .min(tiles.saturating_sub(1));
        let instance = ViewportInstance {
            handle: view.viewport,
            tile_idx: (view.viewport.is_null() && tiles > 0).then_some(active),
            screen_rect: full,
            camera: view.camera.clone(),
            render_mode: view.mode,
            active: false,
            grid_on: false,
            spacing: crate::scene::ViewSpacing::default(),
            paper_sheet: false,
            sheet_over: false,
        };
        let canvas = (size[0] as f32, size[1] as f32);
        let _plotting = self.plotting();
        let mut data = self.for_a_picture(|| {
            self.viewport_data_for(&instance, canvas, None, false, false, true)
        })?;
        // What does not plot hides nothing in the plot.
        let plots = |object: Option<Handle>| object.is_none_or(|object| self.object_plots(object));
        let mut images = Arc::clone(&data.images);
        if !images.iter().all(|image| plots(image.entity)) {
            Arc::make_mut(&mut images).retain(|image| plots(image.entity));
        }
        let mut meshes = Arc::clone(&data.meshes);
        if !meshes.iter().all(|set| plots(set.entity_handle())) {
            Arc::make_mut(&mut meshes).retain(|set| plots(set.entity_handle()));
        }
        let mut faces: Arc<Vec<WireModel>> = Arc::default();
        if flags.face3d_fill {
            // The 3D faces of meshes and of blocks come with the lines. One that
            // is seen through hides nothing.
            let hides = |wire: &&WireModel| {
                let filled = wire.fill_is_3d && !wire.fill_tris.is_empty();
                filled && wire.plot_visible && wire.color[3] >= 0.999
            };
            let wires = data.wires.upgrade();
            let all = data
                .face3d_wires
                .iter()
                .chain(wires.iter().flat_map(|wires| wires.iter()));
            faces = Arc::new(all.filter(hides).cloned().collect());
        }
        data.drop_objects();
        data.face3d_wires = faces;
        match part {
            ViewPart::Points => {
                data.point_clouds = self.plotted_clouds(&data.point_clouds)?;
                data.points_alone = true;
                data.images = images;
                if flags.mesh_fill {
                    data.meshes = meshes;
                }
            }
            ViewPart::Faces { solids } => {
                data.point_clouds = Arc::default();
                data.hidden_line = false;
                data.mesh_fill = true;
                if solids {
                    data.meshes = meshes;
                }
            }
        }
        (
            data.show_3d_edges,
            data.occluded_edges,
            data.display_silhouette,
        ) = (false, false, false);
        data.full_mesh_detail = true;
        data.skip_background = true;
        // The GPU draws it on a thread of its own.
        data._draw_depths_copy = data.draw_depths.upgrade();
        (data.background_image, data.environment_image) = (None, None);
        Some(Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: None,
            viewports: vec![data],
            bg_color: [0.0; 4],
            viewcube_text_color: [1.0; 4],
            selection_color: self.display_settings.selection_color,
            selection_effect: false,
            selection_glow: false,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: None,
            off_canvas: Vec::new(),
            layer_pick: None,
        })
    }

    /// The clouds of a view that plot. `None` when none does.
    #[cfg(not(target_arch = "wasm32"))]
    fn plotted_clouds(
        &self,
        shown: &Arc<crate::scene::model::point_cloud::PointCloudSet>,
    ) -> Option<Arc<crate::scene::model::point_cloud::PointCloudSet>> {
        let plots: Vec<bool> = shown
            .entities
            .iter()
            .map(|cloud| self.object_plots(*cloud))
            .collect();
        if plots.iter().all(|plots| *plots) {
            return (!plots.is_empty()).then(|| Arc::clone(shown));
        }
        let mut kept = crate::scene::model::point_cloud::PointCloudSet {
            point_size: shown.point_size,
            ..Default::default()
        };
        for ((cloud, entity), plots) in shown.clouds.iter().zip(&shown.entities).zip(plots) {
            if plots {
                kept.clouds.push(Arc::clone(cloud));
                kept.entities.push(*entity);
            }
        }
        (!kept.entities.is_empty()).then(|| Arc::new(kept))
    }

    /// Whether the layer of an object plots. What the Selection Sets palette
    /// reveals is for the screen only.
    pub(in crate::scene) fn object_plots(&self, object: Handle) -> bool {
        let document = &self.session.document;
        let layer = document
            .get_entity(object)
            .map(|entity| &entity.common().layer);
        !self.reveal_only(object)
            && layer
                .and_then(|layer| document.layers.get(layer))
                .is_none_or(|layer| layer.is_plottable)
    }

    /// Whether a mesh plots: its object, the reference for a solid in a block,
    /// and the layer the solid itself is on.
    pub(in crate::scene) fn mesh_set_plots(&self, set: &crate::scene::model::mesh_model::MeshLodSet) -> bool {
        set.entity_handle().is_none_or(|object| self.object_plots(object))
            && set
                .effective_layer
                .as_deref()
                .and_then(|layer| self.session.document.layers.get(layer))
                .is_none_or(|layer| layer.is_plottable)
    }

    /// The corners of the boxes of the clouds that the Model tab plots.
    pub fn plotted_cloud_corners(&self) -> Vec<glam::DVec3> {
        let mut corners = Vec::new();
        if !self.has_point_cloud_definition() {
            return corners;
        }
        let _plotting = self.plotting();
        let hidden = self.hidden_clouds();
        let (block, frozen) = (self.content_render_block_handle(), Default::default());
        let walk = self.render_space_layer_walk(block, None);
        self.each_point_cloud(block, &frozen, walk, |cloud, data, _, transform| {
            if hidden.contains(&cloud) || !self.object_plots(cloud) {
                return;
            }
            corners.extend(
                document::entities::point_cloud_ex_corners(data).map(|corner| {
                    let corner = transform.map_or(corner, |transform| transform.apply(corner));
                    glam::DVec3::new(corner.x, corner.y, corner.z)
                }),
            );
        });
        corners
    }
}
