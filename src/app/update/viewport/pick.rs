use super::*;
use crate::scene::pick::point_query::PointArea;
use super::super::util::*;

/// Handles a box preview caught, the time that took, and the same handles in
/// drawing order when a full pick found them.
type BoxPreviewHits = (rustc_hash::FxHashSet<Handle>, BoxSelectTiming, Option<Vec<Handle>>);

/// A selection box in a pane, and the camera that shows it.
struct BoxQuery<'a> {
    edit_cam: &'a Option<crate::scene::view::camera::Camera>,
    bounds: iced::Rectangle,
    a: Point,
    p: Point,
    crossing: bool,
    view: glam::Mat4,
    eye: glam::DVec3,
    wires: &'a crate::scene::WireSet,
}

/// What a selection box may catch, before the exact tests.
struct BoxPickSource {
    a: Point,
    p: Point,
    crossing: bool,
    area: PointArea,
    candidates: crate::scene::pick::interaction_index::InteractionCandidates,
    /// The entities that `candidates` belong to, when the wires are indexed.
    candidate_handles: Option<rustc_hash::FxHashSet<Handle>>,
    /// Block copies the box holds whole.
    caught_copies: Vec<Handle>,
    points: Arc<crate::scene::point_table::PointTable>,
    timing: BoxSelectTiming,
    hit_started: Option<Instant>,
}

/// Return the polar-constrained point while its ray is engaged.
fn polar_constrain_if_near(
    pt: glam::DVec3,
    base: glam::DVec3,
    step_deg: f32,
    start: f64,
    view: PaneView,
    tol_px: f32,
    xf: &crate::app::helpers::UcsXform,
) -> Option<glam::DVec3> {
    let PaneView { bounds, view_rot, eye } = view;
    let snapped = crate::app::helpers::polar_constrain(pt, base, step_deg, start, xf);
    let to_screen =
        |w: glam::DVec3| crate::scene::view::projection::project_screen(view_rot, eye, bounds, w);
    // Behind the eye, screen distance says nothing about how close the
    // constrained point is to the cursor: leave the constraint disengaged.
    let (Some(cursor), Some(candidate)) = (to_screen(pt), to_screen(snapped)) else {
        return None;
    };
    (((cursor.x - candidate.x).powi(2) + (cursor.y - candidate.y).powi(2)).sqrt() <= tol_px)
        .then_some(snapped)
}

impl OpenCADStudio {
    pub(super) fn solid_select_hit(
        &self,
        i: usize,
        p: iced::Point,
        view: PaneView,
        candidate_handles: Option<&rustc_hash::FxHashSet<Handle>>,
        aperture: f32,
    ) -> Option<Handle> {
        let PaneView { bounds, view_rot, eye } = view;
        let scene = &self.tabs[i].scene;
        scene
            .solid_edge_hover_hit(p, view_rot, eye, bounds, candidate_handles, aperture)
            .or_else(|| {
                (!self.tabs[i].wireframe)
                    .then(|| scene.solid_click_hit(p, view_rot, eye, bounds, candidate_handles))?
            })
    }

    pub(super) fn select_command_marker_region(
        &mut self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
        region: MarkerRegion,
    ) -> bool {
        let (view, eye) = match edit_cam {
            Some(camera) => (camera.view_proj_rte(bounds), camera.eye()),
            None => {
                let camera = self.tabs[i].scene.view_state.camera.borrow();
                (camera.view_proj_rte(bounds), camera.eye())
            }
        };
        let context = crate::command::PointPickContext {
            view,
            eye,
            bounds,
            aperture_px: crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
        };
        let remove = self.keys.shift_down || self.selection_ui.select_remove_mode;
        let tab = &mut self.tabs[i];
        let names = tab
            .active_cmd
            .as_mut()
            .map(|command| {
                command.selection_markers_mut().map_or(Vec::new(), |c| c.on_selection_marker_region(
                    &tab.scene,
                    region,
                    context,
                    remove,
                ))
            })
            .unwrap_or_default();
        for name in &names {
            self.command_line
                .push_info(&format!("{} {}", if remove { "−" } else { "+" }, name));
        }
        !names.is_empty()
    }

    /// Where ORTHO and polar draw from in a command that holds the cursor to
    /// a plane of its own (a dynamic block grip: the grip, or the center it
    /// turns around).
    pub(in crate::app) fn command_drafting_base(&self, tab: usize) -> Option<glam::DVec3> {
        self.tabs[tab]
            .active_cmd
            .as_ref()?
            .cursor_constraint()?
            .drafting_base()
    }

    pub(super) fn active_construction_ray(
        &self,
        tab: usize,
        screen: Point,
        cursor: glam::DVec3,
        base: glam::DVec3,
        view: PaneView,
    ) -> Option<(glam::DVec3, glam::DVec3)> {
        let (target, _) = self.drafting_point(tab, screen, cursor, base, view)?;
        Some((base, target))
    }

    /// Whether ORTHO locks the point drawn from the last point. Holding
    /// Shift turns it off for as long as it is held; with ortho off it is
    /// the axis lock instead (`active_axis_lock`). A dimension's location is
    /// not drawn from the last point either: locked to the line through the
    /// second extension-line origin, it would put the dimension line on the
    /// edge the dimension measures (#4230).
    pub(in crate::app) fn drafting_ortho(&self, tab: usize) -> bool {
        self.effective_ortho_mode()
            && !self.keys.shift_down
            && !self.tabs[tab].active_cmd.as_ref().is_some_and(|command| {
                command
                    .dimension_input()
                    .is_some_and(|dimension| dimension.dimension_placement_pending())
            })
    }

    /// Ortho / polar from `base`, for the cursor, the click and grip drags
    /// alike. In-plane the point keeps `base`'s elevation, so the band runs
    /// parallel to the UCS XY plane. In a view that shows the UCS Z axis,
    /// that axis is a drafting direction too (#2000): with the cursor
    /// (`screen`, pane-local) nearer its projection than the in-plane
    /// candidate, the point runs straight up or down from `base`. Returns
    /// the point and whether it lies on that Z axis; `None` while neither
    /// mode is engaged.
    pub(super) fn drafting_point(
        &self,
        tab: usize,
        screen: Point,
        cursor: glam::DVec3,
        base: glam::DVec3,
        view: PaneView,
    ) -> Option<(glam::DVec3, bool)> {
        let PaneView { bounds, view_rot, eye } = view;
        let ortho = self.drafting_ortho(tab);
        if !ortho && !self.prefs.polar {
            return None;
        }
        // A rectangle's opposite corner stays free, or it flattens (#4280),
        // and so does a base point, which nothing is drawn to.
        if self.tabs[tab].active_cmd.as_ref().is_some_and(|command| {
            command
                .point_step_details()
                .is_some_and(|c| c.picks_rectangle_corner() || c.picks_base_point())
        }) {
            return None;
        }
        let xf = self.tabs[tab].ucs_xform();
        let (_, ux, uy, uz) = xf.axes();
        // A cursor on another level than `base` is lifted onto its plane.
        let level = (xf.to_ucs(cursor).z - xf.to_ucs(base).z).abs();
        let cursor = if level > 1e-9 * (1.0 + base.length()) {
            cursor_on_plane(screen, bounds, view_rot, eye, base, uz).unwrap_or(cursor)
        } else {
            cursor
        };
        let planar = if ortho {
            Some(drafting_constrain(
                cursor,
                base,
                &xf,
                self.prefs.isometric_drafting,
                self.prefs.iso_plane,
                self.prefs.snap_angle_deg,
            ))
        } else {
            polar_constrain_if_near(
                cursor,
                base,
                self.prefs.polar_increment_deg,
                self.polar_start(tab).unwrap_or(0.0),
                view,
                self.snapper.osnap_radius_px,
                &xf,
            )
        };
        let to_screen = |w: glam::DVec3| {
            let ndc = view_rot.project_point3((w - eye).as_vec3());
            glam::Vec2::new(
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            )
        };
        let at = glam::Vec2::new(screen.x, screen.y);
        let gap = |w: glam::DVec3| to_screen(w).distance(at);
        let along =
            |dir: glam::DVec3| cursor_on_projected_axis(screen, bounds, view_rot, eye, base, dir);
        // A plan view shows the Z axis end-on: no third direction there.
        let reach = (cursor - base).length();
        let origin = to_screen(base);
        let shown = |dir: glam::DVec3| to_screen(base + dir * reach).distance(origin);
        let z_point = (reach > 0.0 && shown(uz) > 0.05 * shown(ux).max(shown(uy)))
            .then(|| along(uz))
            .flatten();
        let Some(z_point) = z_point else {
            return planar.map(|point| (point, false));
        };
        let z_gap = gap(z_point);
        let planar_gap = if ortho {
            let (a, b, _) = drafting_axes(
                ux,
                uy,
                uz,
                self.prefs.isometric_drafting,
                self.prefs.iso_plane,
                self.prefs.snap_angle_deg,
            );
            [a, b]
                .into_iter()
                .filter_map(along)
                .map(gap)
                .fold(f32::INFINITY, f32::min)
        } else {
            planar.map_or(f32::INFINITY, gap)
        };
        let engaged = ortho || z_gap <= self.snapper.osnap_radius_px;
        if engaged && z_gap < planar_gap {
            Some((z_point, true))
        } else {
            planar.map(|point| (point, false))
        }
    }

    /// The angle in the UCS plane, in radians, that polar angles count from:
    /// the direction of the segment just drawn, when they are measured from
    /// it (POLARMODE 1) and there is one. `None` is the UCS X axis.
    pub(in crate::app) fn polar_start(&self, tab: usize) -> Option<f64> {
        if !self.prefs.polar_relative {
            return None;
        }
        let command = self.tabs[tab].active_cmd.as_ref()?;
        let direction = command.point_step_details()?.last_segment_direction()?;
        let xf = self.tabs[tab].ucs_xform();
        let flat = (xf.to_ucs(direction) - xf.to_ucs(glam::DVec3::ZERO)).truncate();
        (flat.length() > 1e-9).then(|| flat.y.atan2(flat.x))
    }

    pub(in crate::app) fn active_axis_lock(
        &mut self,
        tab: usize,
        cursor: glam::DVec3,
        base: glam::DVec3,
        allowed: bool,
    ) -> Option<glam::DVec3> {
        if let Some(direction) = self.keys.angle_override.filter(|_| allowed) {
            self.keys.axis_lock_dir = Some(direction);
            return self.keys.axis_lock_dir;
        }
        if self.keys.shift_down && allowed && !self.effective_ortho_mode() {
            if self.keys.axis_lock_dir.is_none() {
                // Right after a point is placed the cursor still sits on it
                // and its direction is noise: wait until it has moved away,
                // so each segment takes the axis it is drawn along (#1422).
                let height = self.tabs[tab]
                    .scene
                    .selection
                    .borrow()
                    .view
                    .vp_size
                    .1
                    .max(1.0);
                let ortho_size = self.tabs[tab].scene.view_state.camera.borrow().ortho_size();
                let world_per_px = 2.0 * f64::from(ortho_size) / f64::from(height);
                if (cursor - base).length() < world_per_px * 8.0 {
                    return None;
                }
                let ucs = self.tabs[tab].ucs_xform();
                let start = self.polar_start(tab);
                let axes = crate::app::helpers::LockAxes {
                    polar: self.prefs.polar,
                    step_deg: self.prefs.polar_increment_deg,
                    isometric: self.prefs.isometric_drafting,
                    iso_plane: self.prefs.iso_plane,
                    snap_angle_deg: self.prefs.snap_angle_deg,
                };
                self.keys.axis_lock_dir = axis_lock_capture(cursor, base, start, &ucs, axes);
            }
        } else {
            self.keys.axis_lock_dir = None;
        }
        self.keys.axis_lock_dir
    }

    pub(super) fn active_otrack_hit(
        &self,
        tab: usize,
        cursor: glam::DVec3,
        snap: Option<crate::snap::SnapResult>,
        base: Option<glam::DVec3>,
        drafting: bool,
        view: PaneView,
    ) -> Option<crate::snap::OtrackHit> {
        let PaneView { bounds, view_rot, eye } = view;
        let intersection = snap.filter(|hit| hit.snap_type == crate::snap::SnapType::Intersection);

        // Ordinary object snaps suppress OTRACK. Extension and Intersection are
        // exceptions: both may lie on an active tracking vector.
        if snap.is_some_and(|hit| {
            !matches!(
                hit.snap_type,
                crate::snap::SnapType::Extension | crate::snap::SnapType::Intersection
            )
        }) {
            return None;
        }

        let required_crossing_ray = match snap {
            Some(extension) if extension.snap_type == crate::snap::SnapType::Extension => {
                Some((extension.extension_origin?, extension.extension_dir?))
            }
            _ => None,
        };

        // When Intersection has already won OSNAP selection, test OTRACK at the
        // exact intersection rather than at the free cursor position.
        let track_cursor = intersection.map(|hit| hit.world).unwrap_or(cursor);

        let step = (self.prefs.polar && drafting).then_some(self.prefs.polar_increment_deg);
        let (_, (ucs_x, ucs_y, _)) = self.drafting_grid_basis(tab);

        let mut hit = self.snapper.otrack_snap(
            crate::snap::OtrackQuery {
                cursor_world: track_cursor,
                view_rot,
                eye,
                bounds,
                polar_step_deg: step,
                last_point: base,
                required_crossing_ray,
                ortho: self.drafting_ortho(tab) && drafting,
                ucs_x: ucs_x.as_dvec3(),
                ucs_y: ucs_y.as_dvec3(),
            },
            self.otrack.otrack_active,
        )?;

        if let Some(intersection) = intersection {
            // Only keep the vector when it really passes through the highlighted
            // intersection. This avoids showing an unrelated nearby tracking ray.
            let ndc = view_rot.project_point3((hit.aligned - eye).as_vec3());
            let aligned_screen = iced::Point::new(
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            );

            let dx = aligned_screen.x - intersection.screen.x;
            let dy = aligned_screen.y - intersection.screen.y;

            if dx * dx + dy * dy > 4.0 {
                return None;
            }

            // OTRACK is only providing the visual/reference vector here.
            // Intersection remains the exact picked point.
            hit.aligned = intersection.world;
        }

        Some(hit)
    }

    /// Begin a staged Point Style edit. The active drawing is untouched until
    /// the user accepts the dialog.
    pub(in crate::app) fn begin_point_style_dialog(&mut self) {
        let i = self.active_tab;
        let header = &self.tabs[i].scene.session.document.header;
        let mode = header.point_display_mode;
        let size = header.point_display_size;
        self.point_ui.point_style_tab_id = Some(self.tabs[i].id);
        self.point_ui.point_mode_buf = Some(mode);
        self.point_ui.point_style_keys_active = true;
        self.point_ui.point_size_relative = size <= 0.0;
        self.point_ui.point_size_buf = format!("{}", size.abs());
        self.active_modal = Some(ModalKind::PointStyle);
    }

    /// An arrow key in the Point Style grid: the cell beside, above or
    /// below, picked as a click picks it. It stops at the grid's edges.
    pub(in crate::app) fn point_style_arrow(
        &mut self,
        direction: crate::ui::messages::ArrowKey,
    ) -> iced::Task<Message> {
        use crate::ui::style::point_style::{grid_index, grid_mode, GRID_CELLS, GRID_COLUMNS};
        let Some(mode) = self.point_ui.point_mode_buf.filter(|_| self.point_ui.point_style_keys_active) else {
            return iced::Task::none();
        };
        let next =
            crate::ui::list_keys::step(grid_index(mode), GRID_CELLS, GRID_COLUMNS, direction);
        match next.and_then(grid_mode) {
            Some(mode) => self.update(Message::PointStyle(
                crate::ui::messages::PointStyleMsg::SetMode(mode),
            )),
            None => iced::Task::none(),
        }
    }

    /// Parse and validate the dialog's magnitude without changing the drawing.
    pub(in crate::app) fn validate_point_size_input(&mut self) -> bool {
        let valid = crate::ui::style::point_style::read_size(
            &self.point_ui.point_size_buf,
            self.point_ui.point_size_relative,
        )
        .is_some();
        if !valid {
            self.command_line
                .push_error(crate::t!("Point size must be a valid finite number.").as_ref());
        }
        valid
    }

    /// Commit the staged glyph and size together as one drawing undo step.
    /// Returns false on invalid text so OK can leave the dialog open for repair.
    pub(in crate::app) fn commit_point_style_dialog(&mut self) -> bool {
        // A percent of the screen when relative, else a length.
        let Some(magnitude) = crate::ui::style::point_style::read_size(
            &self.point_ui.point_size_buf,
            self.point_ui.point_size_relative,
        )
        .map(f64::abs) else {
            self.command_line
                .push_error(crate::t!("Point size must be a valid finite number.").as_ref());
            return false;
        };
        let Some(tab_id) = self.point_ui.point_style_tab_id else {
            return false;
        };
        let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            self.command_line
                .push_error(crate::t!("The drawing for Point Style is no longer open.").as_ref());
            return false;
        };

        let mut magnitude = magnitude;
        if !self.point_ui.point_size_relative && magnitude == 0.0 {
            let wpp = self.tabs[i].scene.world_per_pixel().unwrap_or(0.0);
            let viewport_height = self.tabs[i].scene.selection.borrow().view.vp_size.1;
            magnitude = if wpp > 0.0 {
                crate::entities::point::relative_world_size(0.0, wpp, viewport_height)
            } else {
                1.0
            };
            self.point_ui.point_size_buf = format!("{magnitude:.4}");
        }
        let next_size = if self.point_ui.point_size_relative {
            -magnitude
        } else {
            magnitude
        };
        let next_mode = self
            .point_ui.point_mode_buf
            .unwrap_or(self.tabs[i].scene.session.document.header.point_display_mode);
        let header = &self.tabs[i].scene.session.document.header;
        if header.point_display_mode == next_mode && header.point_display_size == next_size {
            return true;
        }

        self.push_undo_snapshot(i, "DDPTYPE");
        let header = &mut self.tabs[i].scene.session.document.header;
        header.point_display_mode = next_mode;
        header.point_display_size = next_size;
        self.tabs[i].scene.invalidate_point_dependencies();
        self.tabs[i].dirty = true;
        true
    }

    /// Stage a replacement for the `mask` bits of PDMODE from the Point Style
    /// (DDPTYPE) dialog. The drawing is changed only when OK commits the stage.
    pub(in crate::app) fn set_point_mode_bits(&mut self, mask: i16, value: i16) {
        if self.point_ui.point_style_tab_id.is_none() {
            return;
        }
        let Some(cur) = self.point_ui.point_mode_buf else {
            return;
        };
        let next = (cur & !mask) | (value & mask);
        self.point_ui.point_mode_buf = Some(next);
    }

    /// Mirror the live grid display + grid-snap toggles onto tab `i`'s active
    /// model tile so a save writes them to that viewport's VPort entry (#121).
    pub(in crate::app) fn sync_vport_display(&mut self, i: usize) {
        let grid_on = self.panels_shown.show_grid;
        let snap_on = self.snapper.grid_snap();
        self.tabs[i]
            .scene
            .set_active_tile_grid_snap(grid_on, snap_on);
    }

    /// Use `spacing` in tab `i`'s active view, and keep it in the drawing. As
    /// the grid toggles, it makes no undo step; it does mark the drawing as
    /// changed, because only a save keeps it.
    pub(in crate::app) fn set_view_spacing(
        &mut self,
        i: usize,
        spacing: crate::scene::ViewSpacing,
    ) {
        if self.tabs[i].scene.active_view_spacing() != spacing {
            self.tabs[i].scene.set_active_view_spacing(spacing);
            self.tabs[i].dirty = true;
        }
        self.use_view_spacing(i, spacing);
    }

    /// Take over the spacing of the active view when another drawing, pane or
    /// viewport became active, or UNDO changed it, since the last message.
    pub(in crate::app) fn follow_view_spacing(&mut self) {
        let i = self.active_tab;
        if let Some(tab) = self.tabs.get(i) {
            let spacing = tab.scene.active_view_spacing();
            if spacing != self.drafting_settings.spacing {
                self.use_view_spacing(i, spacing);
            }
        }
    }

    /// Put `spacing`, of tab `i`, into the live grid and the snap engine.
    fn use_view_spacing(&mut self, i: usize, spacing: crate::scene::ViewSpacing) {
        if self.drafting_settings.spacing != spacing {
            // The Drafting Settings dialog can stay open while another
            // drawing or viewport becomes active: OK must not write the
            // spacing of the last one into it.
            let units = crate::entities::common::UnitContext::from_header(
                &self.tabs[i].scene.session.document.header,
            );
            crate::entities::common::with_unit_context(units, || {
                self.show_toggle_in_drafting_settings(|state| state.show_spacing(&spacing));
            });
        }
        self.drafting_settings.spacing = spacing;
        self.snapper.snap_spacing_x = spacing.snap[0] as f32;
        self.snapper.snap_spacing_y = spacing.snap[1] as f32;
    }

    /// Grid origin plus the rotated/isometric axes used by both drawing and snap.
    pub(in crate::app) fn drafting_grid_basis(
        &self,
        i: usize,
    ) -> (glam::Vec3, (glam::Vec3, glam::Vec3, glam::Vec3)) {
        let (origin, rotation) = self.tabs[i].ucs_grid_basis();
        let x = rotation.transform_vector3(glam::Vec3::X).as_dvec3();
        let y = rotation.transform_vector3(glam::Vec3::Y).as_dvec3();
        let z = rotation.transform_vector3(glam::Vec3::Z).as_dvec3();
        let (x, y, z) = drafting_axes(
            x,
            y,
            z,
            self.prefs.isometric_drafting,
            self.prefs.iso_plane,
            self.prefs.snap_angle_deg,
        );
        (origin, (x.as_vec3(), y.as_vec3(), z.as_vec3()))
    }

    /// Adopt the active viewport's display state into the live toggles. Called
    /// on load and whenever the active tab or viewport changes.
    ///
    /// Grid *snap* (`SnapType::Grid`) is deliberately NOT adopted here: it stays
    /// off by default everywhere and is controlled solely by the user's snap
    /// toggle, so it never silently leaks into object-snap when entering a
    /// viewport whose stored `snap_on` flag happens to be set.
    pub(in crate::app) fn adopt_view_display(&mut self, i: usize) {
        if let Some((grid_on, _snap_on)) = self.tabs[i].scene.active_tile_grid_snap() {
            self.panels_shown.show_grid = grid_on;
        }
        self.use_view_spacing(i, self.tabs[i].scene.active_view_spacing());
        if let Some((on, at_origin)) = self.tabs[i].scene.session.active_vport_ucs_icon() {
            self.prefs.show_ucs_icon = on;
            self.ribbon.set_ucs_icon(on);
            self.prefs.ucs_icon_at_origin = at_origin;
        }
        let ortho =
            self.tabs[i].scene.active_camera_projection() == crate::scene::Projection::Orthographic;
        self.ribbon.set_ortho(ortho);
    }

    pub(in crate::app) fn sync_render_mode_to_active_tile(&mut self, i: usize) {
        use document::entities::ViewportRenderMode as M;
        if self.tabs[i].scene.session.current_layout != "Model" {
            return;
        }
        let mode = self.tabs[i].scene.active_model_tile_render_mode();
        if self.tabs[i].render_mode == mode {
            return;
        }
        let label = match mode {
            M::Wireframe2D => "Wireframe 2D",
            M::Wireframe3D => "Wireframe 3D",
            M::HiddenLine => "Hidden Line",
            M::FlatShaded => "Flat Shaded",
            M::GouraudShaded => "Gouraud Shaded",
            M::FlatShadedWithEdges => "Flat Shaded + Edges",
            M::GouraudShadedWithEdges => "Gouraud Shaded + Edges",
        };
        self.tabs[i].render_mode = mode;
        let wf = matches!(mode, M::Wireframe2D | M::Wireframe3D);
        self.tabs[i].wireframe = wf;
        self.ribbon.set_wireframe(wf);
        self.tabs[i].visual_style = label.into();
        // No geometry bump, as in `apply_render_mode`: every render pass keys
        // on the pane's own mode.
    }

    /// Project a pane-local cursor onto the active drawing plane and return a
    /// **model-space** point. Inside a floating viewport `edit_cam` is the
    /// viewport's own camera (a target-plane / UCS pick there already yields
    /// model coords); otherwise the paper camera projects onto the sheet and
    /// the result is mapped paper→model. Used by the readout, snap and click
    /// paths so all three agree on the cursor's model location.
    pub(in crate::app) fn cursor_model_point(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        p: iced::Point,
        bounds: iced::Rectangle,
    ) -> glam::DVec3 {
        // Model-space input always belongs to a drawing plane. With no active
        // UCS that plane is world XY; using the camera target plane and only
        // clearing Z afterwards shifts the picked point on screen in an
        // oblique view. Plain paper space still uses the camera target plane.
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_plane()))
                .or_else(|| {
                    let (normal, origin) = match self.tabs[i].active_ucs.as_ref() {
                        Some(ucs) => (
                            ucs_z_axis(ucs),
                            glam::DVec3::new(ucs.origin.x, ucs.origin.y, ucs.origin.z),
                        ),
                        None => (glam::DVec3::Z, glam::DVec3::ZERO),
                    };
                    Some((normal, origin + normal * self.drafting_elevation(i)))
                })
        } else {
            None
        };
        let pick = |cam: &crate::scene::view::camera::Camera| match plane {
            Some((normal, origin)) => cam.pick_on_plane(p, bounds, normal.as_vec3(), origin),
            None => cam.pick_on_target_plane(p, bounds),
        };
        match edit_cam {
            Some(cam) => pick(cam),
            None => {
                let paper = {
                    let c = self.tabs[i].scene.view_state.camera.borrow();
                    pick(&c)
                };
                self.tabs[i].scene.paper_to_model(paper)
            }
        }
    }

    /// An acquired planar profile can lie away from the current UCS plane.
    /// Reproject the cursor onto that profile before using it as a drag anchor
    /// or looking for its supporting solid face.
    pub(in crate::app) fn profile_pick_point(
        &self,
        i: usize,
        handle: Handle,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        cursor: iced::Point,
        bounds: iced::Rectangle,
    ) -> Option<glam::DVec3> {
        let entity = self.tabs[i].scene.session.document.get_entity(handle)?;
        let (plane, _, _) = crate::scene::model::presspull_model::profile_geometry(entity)?;
        let normal = glam::DVec3::from_array(plane.normal()?).as_vec3();
        let origin = glam::DVec3::from_array(plane.origin);
        let point = match edit_cam {
            Some(camera) => camera.pick_on_plane(cursor, bounds, normal, origin),
            None => self.tabs[i]
                .scene
                .view_state.camera
                .borrow()
                .pick_on_plane(cursor, bounds, normal, origin),
        };
        point.is_finite().then_some(point)
    }

    /// A deferred solid pick: a face seen edge-on under the cursor first,
    /// since it draws as a line the ray never meets, then the face the ray
    /// meets.
    pub(super) fn solid_pick_point(
        &self,
        i: usize,
        handle: Handle,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        cursor: iced::Point,
        view: PaneView,
    ) -> Option<glam::DVec3> {
        let PaneView { bounds, view_rot, eye } = view;
        let scene = &self.tabs[i].scene;
        let camera = edit_cam
            .clone()
            .unwrap_or_else(|| scene.view_state.camera.borrow().clone());
        let view = (camera.rotation * glam::Vec3::NEG_Z).as_dvec3();
        let reach = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) as f64
            * camera.ortho_size() as f64
            * 2.0
            / (bounds.height as f64).max(1.0);
        crate::scene::model::presspull_model::edge_on_face_point(
            scene,
            handle,
            camera.pick_on_target_plane(cursor, bounds),
            view,
            reach,
        )
        .or_else(|| scene.solid_click_point_for(cursor, view_rot, eye, bounds, handle))
    }

    /// Call `f` with the sub-object pick at the pane point `p`.
    fn with_sub_pick<R>(
        &mut self,
        i: usize,
        p: iced::Point,
        bounds: iced::Rectangle,
        f: impl FnOnce(&mut Scene, &crate::scene::sub_select::SubPick, glam::Mat4, glam::DVec3) -> R,
    ) -> R {
        let (view_rot, eye) = {
            let cam = self.tabs[i].scene.view_state.camera.borrow();
            (cam.view_proj_rte(bounds), cam.eye())
        };
        let to_screen = |world: glam::DVec3| {
            let s = scene::pick::hit_test::world_to_screen(world, view_rot, eye, bounds);
            [f64::from(s.x), f64::from(s.y)]
        };
        let pick = crate::scene::sub_select::SubPick {
            to_screen: &to_screen,
            at: [f64::from(p.x), f64::from(p.y)],
            reach: f64::from(crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box).max(6.0)),
            modes: self.prefs.sub_modes(),
        };
        f(&mut self.tabs[i].scene, &pick, view_rot, eye)
    }

    /// The segment or vertex of the polyline under the pane point `p` a
    /// Ctrl+click takes, and the object drawn there whatever it is.
    pub(in crate::app) fn path_part_under(
        &mut self,
        i: usize,
        p: iced::Point,
        bounds: iced::Rectangle,
    ) -> (Option<(Handle, u32, glam::DVec3)>, Option<Handle>) {
        let aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let near = self.cursor_model_point(i, &None, p, bounds);
        self.with_sub_pick(i, p, bounds, |scene, pick, view_rot, eye| {
            let wires = scene.pick_wires_near(near, aperture * 2.0, view_rot, eye, bounds);
            let hit = scene::pick::hit_test::click_hit(
                p,
                &wires,
                PaneView { bounds, view_rot, eye },
                scene.lineweights_shown(),
                aperture,
                &scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name)
            .filter(|handle| !scene.is_layer_locked(*handle));
            drop(wires);
            let path = hit.filter(|handle| {
                scene
                    .session
                    .document
                    .get_entity(*handle)
                    .is_some_and(crate::scene::sub_select::is_path_entity)
            });
            let part = path.and_then(|handle| Some((handle, scene.sub_part_at(handle, pick, None)?, near)));
            (part, hit)
        })
    }

    /// The face, edge or vertex of the solid, surface, region or mesh under
    /// the pane point `p` a Ctrl+click takes, with the point of it there.
    pub(in crate::app) fn body_part_under(
        &mut self,
        i: usize,
        p: iced::Point,
        bounds: iced::Rectangle,
    ) -> Option<(Handle, u32, glam::DVec3)> {
        if self.tabs[i].scene.session.current_layout != "Model" {
            return None;
        }
        self.with_sub_pick(i, p, bounds, |scene, pick, view_rot, eye| {
            let (handle, point) = scene.solid_click_hit_point(p, view_rot, eye, bounds)?;
            if scene.is_layer_locked(handle) || !scene.passes_selection_filter(handle) {
                return None;
            }
            Some((handle, scene.sub_part_at(handle, pick, Some(point))?, point))
        })
    }

    /// Every part at the pane point `p`, near and hidden behind, of the
    /// polylines, solids and meshes there.
    pub(in crate::app) fn all_parts_under(
        &mut self,
        i: usize,
        p: iced::Point,
        bounds: iced::Rectangle,
        near: glam::DVec3,
    ) -> Vec<(Handle, u32, glam::DVec3)> {
        let aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let model = self.tabs[i].scene.session.current_layout == "Model";
        self.with_sub_pick(i, p, bounds, |scene, pick, view_rot, eye| {
            let wires = scene.pick_wires_near(near, aperture * 2.0, view_rot, eye, bounds);
            let mut handles: Vec<Handle> = scene::pick::hit_test::click_hits_all(
                p,
                &wires,
                view_rot,
                eye,
                bounds,
                scene.lineweights_shown(),
                aperture,
            )
            .into_iter()
            .filter_map(Scene::handle_from_wire_name)
            .collect();
            drop(wires);
            if model {
                handles.extend(scene.solid_hits_all(p, crate::scene::PickView { view_rot, eye, bounds }, None, aperture, true));
            }
            let mut seen = rustc_hash::FxHashSet::default();
            handles.retain(|&handle| {
                seen.insert(handle) && !scene.is_layer_locked(handle) && scene.passes_selection_filter(handle)
            });
            let mut found = Vec::new();
            for handle in handles {
                let depth = |at: glam::DVec3| f64::from(view_rot.project_point3((at - eye).as_vec3()).z);
                found.extend(
                    scene
                        .sub_parts_under(handle, pick, &depth, near)
                        .into_iter()
                        .map(|(key, at)| (handle, key, at)),
                );
            }
            found
        })
    }

    /// The closed area round the pane point `p`, on the working plane, where
    /// no object is (SELECTIONMODES 4).
    pub(in crate::app) fn boundary_under(
        &mut self,
        i: usize,
        p: iced::Point,
        bounds: iced::Rectangle,
    ) -> Option<crate::scene::PickedBoundary> {
        use crate::scene::model::presspull_model;
        if !self.prefs.sub_modes().has(crate::scene::SubModes::BOUNDARIES)
            || self.tabs[i].scene.session.current_layout != "Model"
        {
            return None;
        }
        let surface = self.with_sub_pick(i, p, bounds, |scene, _, view_rot, eye| {
            scene.solid_click_hit_point(p, view_rot, eye, bounds)
        });
        let (handle, point) = match surface {
            Some((handle, point)) => (Some(handle), point),
            None => (None, self.cursor_model_point(i, &None, p, bounds)),
        };
        if let Some(handle) = handle {
            self.tabs[i].scene.restore_solid_models(&[handle]);
        }
        let plane = self.tabs[i].ucs_xform().working_plane();
        let target = presspull_model::resolve_target(&self.tabs[i].scene, handle, point, plane, false).ok()?;
        // A whole face is picked as a face.
        if matches!(target.kind, presspull_model::PresspullTargetKind::Face { .. })
            && self.prefs.sub_modes().has(crate::scene::SubModes::FACES)
        {
            return None;
        }
        let outline = presspull_model::target_outline(&target);
        (!outline.is_empty()).then(|| crate::scene::PickedBoundary { at: point.to_array(), outline })
    }

    /// Pick `picked` as a sub-object, or drop it when it is picked already.
    pub(in crate::app) fn toggle_boundary(&mut self, i: usize, picked: crate::scene::PickedBoundary) {
        let session = &mut self.tabs[i].scene.session;
        let set = &mut session.selection_set.boundaries;
        match set.iter().position(|other| other.outline == picked.outline) {
            Some(at) => {
                set.remove(at);
            }
            None => set.push(picked),
        }
        session.bump_selection_set();
        self.tabs[i].scene.set_part_hover(None);
        self.tabs[i].scene.set_boundary_hover(&[]);
    }

    /// The click on part `key` of `handle`: pick it or drop it. `prompt`: the
    /// Select objects: prompt in SUbobject mode takes the selection on.
    pub(in crate::app) fn take_sub_part(
        &mut self,
        i: usize,
        handle: Handle,
        key: u32,
        point: glam::DVec3,
        prompt: bool,
    ) -> iced::Task<Message> {
        let scene = &mut self.tabs[i].scene;
        scene.toggle_sub(handle, key, point);
        scene.set_part_hover(None);
        scene.selection.borrow_mut().clear_left_selection_gesture();
        if prompt {
            return self.feed_subobject_pick(Some(handle));
        }
        self.refresh_properties();
        iced::Task::none()
    }

    // Projection + hit-test wires for the active pane. Inside a floating
    // viewport (`edit_cam` Some) it returns the viewport camera and the live
    // **model** wires, so wire / hatch picking lands on the entity under the
    // cursor exactly where the GPU draws it; otherwise the model/paper camera
    // and the normal hit-test wires. `bounds` is the pane-local rectangle.

    /// Keep only the latest cursor position until a window frame can answer it.
    pub(in crate::app) fn queue_box_selection_preview(&mut self, i: usize, p: Point) {
        let tab = &self.tabs[i];
        let enabled = match tab.active_cmd.as_ref() {
            None => self.theme.model_space.selection_preview & 1 != 0,
            Some(command) => {
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()) && self.theme.model_space.selection_preview & 2 != 0
            }
        };
        let selection = tab.scene.selection.borrow();
        let active = selection.gesture.box_anchor.is_some() || selection.gesture.poly_active;
        drop(selection);
        if enabled && active && !tab.orbit_mode && !tab.pan_mode && !tab.zoom_dynamic_mode {
            self.pointer_pulses.box_preview_pending = Some((p, i, tab.id));
        } else {
            self.pointer_pulses.box_preview_pending = None;
            self.pointer_pulses.box_preview_due = None;
            self.pointer_pulses.box_preview_cache = None;
            // A Fence / polygon being picked keeps its own preview.
            let path = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_options().and_then(|c| c.selection_path()).is_some());
            if !path {
                self.tabs[i].scene.set_box_hover_highlights(&[]);
            }
        }
    }

    pub(in crate::app) fn on_box_preview_tick(&mut self) -> Task<Message> {
        let Some((p, i, tab_id)) = self.pointer_pulses.box_preview_pending else {
            return Task::none();
        };
        if i != self.active_tab || i >= self.tabs.len() || self.tabs[i].id != tab_id || {
            let state = self.tabs[i].scene.selection.borrow();
            state.gesture.box_anchor.is_none() && !state.gesture.poly_active
        } {
            self.pointer_pulses.box_preview_pending = None;
            self.pointer_pulses.box_preview_due = None;
            self.pointer_pulses.box_preview_cache = None;
            if i < self.tabs.len() && self.tabs[i].id == tab_id {
                self.tabs[i].scene.set_box_hover_highlights(&[]);
            }
            return Task::none();
        }
        // A coalesced input position is newer than the pending preview. Wait
        // until the move handler has installed that position instead of
        // briefly drawing a preview for a cursor the user has already left.
        if self.pointer_pulses.move_owed.is_some_and(|(_, tab)| tab == i)
            || self.pointer_pulses.box_preview_due.is_some_and(|due| Instant::now() < due)
        {
            return Task::none();
        }
        self.pointer_pulses.box_preview_pending = None;
        let started = Instant::now();
        self.refresh_box_selection_preview(i, p);
        // Heavy previews yield time to pointer input. A stopped pointer still
        // receives its last queued position on a later frame.
        let cost = started.elapsed();
        let next_frame = started + std::time::Duration::from_millis(16);
        let recovery = Instant::now() + cost.min(std::time::Duration::from_millis(100));
        self.pointer_pulses.box_preview_due = Some(next_frame.max(recovery));
        Task::none()
    }

    /// SELECTIONPREVIEW while a selection box is drawn (#2172): what the box
    /// would catch with its corner at `p` (canvas pixels) rolls over before
    /// the release commits it, with the release's filters.
    /// Lights what the lasso would take if it ended at the canvas point `p`.
    fn preview_lasso_hits(&mut self, i: usize, p: Point) {
        self.pointer_pulses.box_preview_cache = None;
        let canvas_size = self.tabs[i].scene.selection.borrow().view.vp_size;
        let (tile, edit_cam) = self.pane_frame(i, canvas_size);
        let bounds = iced::Rectangle::new(Point::ORIGIN, tile.size());
        let (mut handles, _) =
            self.lasso_selection_handles(i, &edit_cam, bounds, p, Point::new(tile.x, tile.y));
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        self.tabs[i].scene.set_box_hover_highlights_limited(
            &handles,
            self.theme.model_space.selection_preview_limit as usize,
        );
    }

    /// The index that lets the box preview update its last result. Only a
    /// plain view of model space has one.
    fn box_preview_index(
        &self,
        i: usize,
        query: &BoxQuery,
    ) -> Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>> {
        let flat = query.view.z_axis.x.abs() < 1e-9
            && query.view.z_axis.y.abs() < 1e-9
            && (query.view.w_axis.w - 1.0).abs() < 1e-6;
        // Only the resident flat model-space path has the complete whole-wire
        // broad-phase guarantees needed to update a previous result safely.
        let eligible = flat
            && query.edit_cam.is_none()
            && self.tabs[i].scene.session.current_layout == "Model"
            && self.tabs[i].active_ucs.is_none()
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_none_or(|c| c.cursor_constraint().and_then(|c| c.cursor_plane()).is_none());
        eligible
            .then(|| {
                self.tabs[i]
                    .scene
                    .box_preview_interaction_index(&query.wires.wires, query.bounds.height)
            })
            .flatten()
    }

    /// Updates the last preview by testing only what lies between the old box
    /// and the new one. Returns how many entities that touched, and the new
    /// hits, or `None` for those when the box needs a full pick.
    fn update_box_preview_hits(
        &self,
        i: usize,
        query: &BoxQuery,
        index: &Arc<crate::scene::pick::interaction_index::InteractionIndex>,
        mut cache: crate::app::BoxPreviewCache,
    ) -> (usize, Option<BoxPreviewHits>) {
        let &BoxQuery { bounds, a, p, crossing, view, eye, wires, .. } = query;
        let Some(new_rect) = box_preview_rect(a, p, bounds) else {
            return (0, None);
        };
        let scene = &self.tabs[i].scene;
        let same_source = cache.tab_id == self.tabs[i].id
            && cache.geometry_epoch == scene.epochs.geometry_epoch
            && cache.camera_generation == scene.epochs.camera_generation
            && cache.anchor == a
            && cache.crossing == crossing
            && cache.bounds == bounds
            && cache.view == view
            && cache.eye == eye
            && cache.wires.ptr_eq(wires)
            && Arc::ptr_eq(&cache.index, index);
        let Some(old_rect) = same_source
            .then(|| box_preview_rect(cache.anchor, cache.cursor, bounds))
            .flatten()
        else {
            return (0, None);
        };
        let mut bands = Vec::new();
        box_rect_subtract(old_rect, new_rect, &mut bands);
        box_rect_subtract(new_rect, old_rect, &mut bands);
        let changed_area: f32 = bands.iter().map(|(x, y)| (y.x - x.x) * (y.y - x.y)).sum();
        let full_area = (new_rect[2] - new_rect[0]) * (new_rect[3] - new_rect[1]);
        // A large reversal is cheaper and simpler as a full pick. The test
        // keeps a NaN area on that side.
        let small_change = changed_area <= full_area * 0.75;
        if !small_change {
            return (0, None);
        }
        let Some(affected) =
            self.box_preview_affected_handles(i, query, &bands)
        else {
            return (0, None);
        };
        if bands.is_empty() {
            return (affected.len(), Some((cache.handles, BoxSelectTiming::default(), cache.ordered_hits)));
        }
        let hits = self
            .box_selection_handles_filtered(i, query, &affected)
            .map(|(hits, timing)| {
                cache.handles.retain(|handle| !affected.contains(handle));
                cache.handles.extend(hits);
                (cache.handles, timing, None)
            });
        (affected.len(), hits)
    }

    pub(in crate::app) fn refresh_box_selection_preview(&mut self, i: usize, p: iced::Point) {
        let enabled = match self.tabs[i].active_cmd.as_ref() {
            None => self.theme.model_space.selection_preview & 1 != 0,
            Some(command) => {
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()) && self.theme.model_space.selection_preview & 2 != 0
            }
        };
        let navigating =
            self.tabs[i].orbit_mode || self.tabs[i].pan_mode || self.tabs[i].zoom_dynamic_mode;
        let lasso_active = self.tabs[i].scene.selection.borrow().gesture.poly_active;
        if lasso_active && enabled && !navigating {
            self.preview_lasso_hits(i, p);
            return;
        }
        let (anchor, crossing) = {
            let sel = self.tabs[i].scene.selection.borrow();
            let anchor = sel.gesture.box_anchor;
            let crossing = match anchor {
                Some(a) if !sel.gesture.box_crossing_locked => p.x < a.x,
                _ => sel.gesture.box_crossing,
            };
            (anchor, crossing)
        };
        let Some(anchor) = anchor.filter(|_| enabled && !navigating) else {
            self.pointer_pulses.box_preview_cache = None;
            self.tabs[i].scene.set_box_hover_highlights(&[]);
            return;
        };
        let canvas_sz = self.tabs[i].scene.selection.borrow().view.vp_size;
        let (tile, edit_cam) = self.pane_frame(i, canvas_sz);
        let local = |point: iced::Point| iced::Point::new(point.x - tile.x, point.y - tile.y);
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, tile.size());
        let (a, p) = (local(anchor), local(p));
        let started = crate::perf::enabled().then(Instant::now);
        let (view, eye, wires) = self.pick_view(i, &edit_cam, bounds);
        let query = BoxQuery { edit_cam: &edit_cam, bounds, a, p, crossing, view, eye, wires: &wires };
        let index = self.box_preview_index(i, &query);
        let cache = self.pointer_pulses.box_preview_cache.take();
        let (affected_count, cached_hits) = match (index.as_ref(), cache) {
            (Some(index), Some(cache)) => self.update_box_preview_hits(i, &query, index, cache),
            _ => (0, None),
        };
        let incremental = cached_hits.is_some();
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let (mut raw_hits, timing, mut ordered_hits) = match cached_hits {
            Some(cached) => cached,
            None => {
                let (hits, timing) = self.box_selection_handles(i, &edit_cam, bounds, a, p, crossing);
                (hits.iter().copied().collect(), timing, Some(hits))
            }
        };
        // An opt-in diagnostic checks the optimization against the original
        // full pick on real drawings. The reference result wins on mismatch.
        #[cfg(not(target_arch = "wasm32"))]
        if incremental && std::env::var_os("OCS_VERIFY_BOX_PREVIEW").is_some() {
            let (reference, _) = self.box_selection_handles(i, &edit_cam, bounds, a, p, crossing);
            let reference_set: rustc_hash::FxHashSet<_> = reference.iter().copied().collect();
            if reference_set != raw_hits {
                eprintln!("[perf] box-preview incremental mismatch; used full result");
                raw_hits = reference_set;
                ordered_hits = Some(reference);
            } else {
                crate::perf_record!("[perf] box-preview incremental verified");
            }
        }
        let mut handles: Vec<Handle> = raw_hits.iter().copied().collect();
        if let Some(index) = index {
            self.pointer_pulses.box_preview_cache = Some(crate::app::BoxPreviewCache {
                tab_id: self.tabs[i].id,
                geometry_epoch: self.tabs[i].scene.epochs.geometry_epoch,
                camera_generation: self.tabs[i].scene.epochs.camera_generation,
                anchor: a,
                cursor: p,
                crossing,
                bounds,
                view,
                eye,
                wires,
                index,
                handles: raw_hits,
                ordered_hits,
                #[cfg(test)]
                incremental,
            });
        }
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        self.tabs[i].scene.set_box_hover_highlights_limited(
            &handles,
            self.theme.model_space.selection_preview_limit as usize,
        );
        let elapsed = crate::perf::elapsed_ms(started);
        if elapsed >= 4.0 {
            crate::perf_record!(
                "[perf] box-preview total={elapsed:.1}ms incremental={incremental} affected={affected_count} candidates={:.1}ms handles={:.1}ms wires={:.1}ms hatch={:.1}ms hit={:.1}ms picked={}",
                timing.candidates, timing.handles, timing.wires, timing.hatch, timing.hit, handles.len(),
            );
        }
    }

    /// Broad-phase entities along the changed edges, plus fills and meshes
    /// that cannot be inferred from wire bounds alone. `None` falls back to
    /// the full, unchanged selection implementation.
    fn box_preview_affected_handles(
        &self,
        i: usize,
        query: &BoxQuery,
        bands: &[(Point, Point)],
    ) -> Option<rustc_hash::FxHashSet<Handle>> {
        let &BoxQuery { edit_cam, bounds, view, eye, wires, .. } = query;
        let scene = &self.tabs[i].scene;
        let mut affected = scene.box_preview_non_wire_handles();
        for &(a, b) in bands {
            let points = [a, Point::new(a.x, b.y), b, Point::new(b.x, a.y)];
            let world_aabb = points
                .map(|p| self.cursor_model_point(i, edit_cam, p, bounds))
                .into_iter()
                .fold(
                    [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ],
                    |mut aabb, p| {
                        aabb[0] = aabb[0].min(p.x);
                        aabb[1] = aabb[1].min(p.y);
                        aabb[2] = aabb[2].max(p.x);
                        aabb[3] = aabb[3].max(p.y);
                        aabb
                    },
                );
            let rect = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
            let candidates = scene.interaction_box_candidates(
                Arc::clone(&wires.wires),
                world_aabb,
                rect,
                view,
                eye,
                bounds,
            );
            // Materializing block stubs turns an indexed result into shared
            // runs, but retains the XY query that produced it.
            if candidates.query_aabb().is_none() || candidates.segments().is_some() {
                return None;
            }
            affected.extend(scene.interaction_candidate_handles(&candidates)?);
            affected.extend(wires.points.handles_near(&PointArea {
                aabb: world_aabb,
                rect,
                view_rot: view,
                eye,
                bounds,
            }));
        }
        Some(affected)
    }

    /// The entities a selection box from `a` to `p` (tile pixels) catches,
    /// as a window or crossing, through the wire, hatch and mesh tests — the
    /// one box test the drag and click-move-click gestures and automation
    /// share. The selection filter is the caller's.
    pub(in crate::app) fn box_selection_handles(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
        a: iced::Point,
        p: iced::Point,
        crossing: bool,
    ) -> (Vec<Handle>, BoxSelectTiming) {
        let source = self.box_pick_source(i, edit_cam, bounds, a, p, crossing);
        self.box_pick_hits(i, source, edit_cam.is_some(), None)
    }

    pub(super) fn box_selection_handles_for_commit(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
        area: PickBox,
        preview: Option<&crate::app::BoxPreviewCache>,
    ) -> (Vec<Handle>, BoxSelectTiming) {
        let PickBox { a: anchor, p: cursor, crossing } = area;
        let tab = &self.tabs[i];
        if let Some(cache) = preview.filter(|cache| {
            edit_cam.is_none()
                && tab.scene.session.current_layout == "Model"
                && tab.active_ucs.is_none()
                && tab.active_cmd.as_ref()
                    .is_none_or(|c| c.cursor_constraint().and_then(|c| c.cursor_plane()).is_none())
                && cache.ordered_hits.is_some()
                && cache.tab_id == tab.id
                && cache.geometry_epoch == tab.scene.epochs.geometry_epoch
                && cache.camera_generation == tab.scene.epochs.camera_generation
                && cache.anchor == anchor
                && cache.cursor == cursor
                && cache.bounds == bounds
                && cache.crossing == crossing
        }) {
            let (view, eye, wires) = self.pick_view(i, edit_cam, bounds);
            if view == cache.view
                && eye == cache.eye
                && wires.ptr_eq(&cache.wires)
                && tab.scene.box_preview_interaction_index(&wires.wires, bounds.height)
                    .is_some_and(|index| Arc::ptr_eq(&index, &cache.index))
            {
                if let Some(handles) = &cache.ordered_hits {
                    return (handles.clone(), BoxSelectTiming::default());
                }
            }
        }
        self.box_selection_handles(i, edit_cam, bounds, anchor, cursor, crossing)
    }

    /// When `only` is supplied, do the existing exact whole-box tests only
    /// for those entities. A source that cannot be restricted without changing
    /// its hit-test semantics signals the caller to perform a full pick.
    fn box_selection_handles_filtered(
        &self,
        i: usize,
        query: &BoxQuery,
        only: &rustc_hash::FxHashSet<Handle>,
    ) -> Option<(Vec<Handle>, BoxSelectTiming)> {
        let &BoxQuery { edit_cam, bounds, a, p, crossing, .. } = query;
        let mut source = self.box_pick_source(i, edit_cam, bounds, a, p, crossing);
        if !source.candidates.retain_box_handles(only) {
            return None;
        }
        source
            .candidate_handles
            .as_mut()?
            .retain(|handle| only.contains(handle));
        source.caught_copies.retain(|handle| only.contains(handle));
        Some(self.box_pick_hits(i, source, edit_cam.is_some(), Some(only)))
    }

    /// What a box from `a` to `p` may catch, by the broad phase alone.
    fn box_pick_source(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
        a: iced::Point,
        p: iced::Point,
        crossing: bool,
    ) -> BoxPickSource {
        let (view_rot, eye, crate::scene::WireSet { wires: all_wires, points }) =
            self.pick_view(i, edit_cam, bounds);
        let world_aabb = [a, iced::Point::new(a.x, p.y), p, iced::Point::new(p.x, a.y)]
            .map(|point| self.cursor_model_point(i, edit_cam, point, bounds))
            .into_iter()
            .fold(
                [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ],
                |mut aabb, world| {
                    aabb[0] = aabb[0].min(world.x);
                    aabb[1] = aabb[1].min(world.y);
                    aabb[2] = aabb[2].max(world.x);
                    aabb[3] = aabb[3].max(world.y);
                    aabb
                },
            );
        // A large box selection was slow and two guesses about which step
        // owns the time were both wrong, so each step is timed.
        let mut timing = BoxSelectTiming::default();
        let t_sel = crate::perf::enabled().then(Instant::now);
        let rect = [a.x.min(p.x), a.y.min(p.y), a.x.max(p.x), a.y.max(p.y)];
        let (candidates, caught_copies) = if crossing {
            self.tabs[i].scene.interaction_crossing_box_candidates(
                all_wires, world_aabb, rect, view_rot, eye, bounds,
            )
        } else {
            let candidates = self.tabs[i]
                .scene
                .interaction_box_candidates(all_wires, world_aabb, rect, view_rot, eye, bounds);
            (candidates, Vec::new())
        };
        timing.candidates = crate::perf::elapsed_ms(t_sel);
        let hit_started = crate::perf::enabled().then(Instant::now);
        let candidate_handles = self.tabs[i].scene.interaction_candidate_handles(&candidates);
        BoxPickSource {
            a,
            p,
            crossing,
            area: PointArea { aabb: world_aabb, rect, view_rot, eye, bounds },
            candidates,
            candidate_handles,
            caught_copies,
            points,
            timing,
            hit_started,
        }
    }

    /// The entities of `source` that the box really catches. `clip` is set in
    /// a floating viewport; `only` leaves out all other entities.
    fn box_pick_hits(
        &self,
        i: usize,
        source: BoxPickSource,
        clip: bool,
        only: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> (Vec<Handle>, BoxSelectTiming) {
        let BoxPickSource {
            a,
            p,
            crossing,
            area,
            candidates,
            candidate_handles,
            mut caught_copies,
            points,
            mut timing,
            hit_started,
        } = source;
        let PointArea { view_rot, eye, bounds, .. } = area;
        let scene = &self.tabs[i].scene;
        timing.handles = crate::perf::elapsed_ms(hit_started);
        let mut handles: Vec<Handle> =
            scene::pick::hit_test::box_hit_clipped(
                a,
                p,
                crossing,
                &candidates,
                view_rot,
                eye,
                bounds,
                clip,
            )
                .into_iter()
                .filter_map(Scene::handle_from_wire_name)
                .collect();
        handles.extend(points.handles_hit(&area, true, only, |wires| {
            scene::pick::hit_test::box_hit_clipped(a, p, crossing, wires, view_rot, eye, bounds, clip)
                .into_iter()
                .filter_map(Scene::handle_from_wire_name)
                .collect()
        }));
        // Block copies the crossing box holds whole were caught before
        // their wires were expanded.
        if !caught_copies.is_empty() {
            let hit: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
            caught_copies.retain(|handle| !hit.contains(handle));
            handles.append(&mut caught_copies);
        }
        timing.wires = crate::perf::elapsed_ms(hit_started);
        handles.extend(scene::pick::hit_test::box_hit_hatch(
            a,
            p,
            crossing,
            &scene.visible_hatches_for_click(candidate_handles.as_ref()),
            PaneView { bounds, view_rot, eye },
            candidate_handles.as_ref(),
        ));
        handles.extend(scene::pick::hit_test::box_hit_insert_hatch(
            a,
            p,
            crossing,
            scene.insert_hatches_for_click().as_ref(),
            PaneView { bounds, view_rot, eye },
            candidate_handles.as_ref(),
        ));
        timing.hatch = crate::perf::elapsed_ms(hit_started);
        // A crossing box has already caught what its edges reach; those
        // solids need no second test against their triangles (#1872).
        let caught: Option<rustc_hash::FxHashSet<Handle>> =
            crossing.then(|| handles.iter().copied().collect());
        handles.extend(scene.mesh_box_hit(
            a,
            p,
            crossing,
            crate::scene::PickView { view_rot, eye, bounds },
            caught.as_ref(),
        ));
        handles.extend(scene.block_mesh_box_hit(
            a,
            p,
            crossing,
            crate::scene::PickView { view_rot, eye, bounds },
            caught.as_ref(),
        ));
        // Reference-only entities (API v9) are plugin-owned display geometry:
        // a box/window selection must not pick them.
        handles.retain(|h| !scene.session.is_reference_only(*h));
        if let Some(only) = only {
            // Mesh pickers currently scan all solid instances; restrict their
            // results too, so the cache only replaces affected entities.
            handles.retain(|handle| only.contains(handle));
        }
        timing.hit = crate::perf::elapsed_ms(hit_started);
        (handles, timing)
    }

    pub(in crate::app) fn pick_view(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> (
        glam::Mat4,
        glam::DVec3,
        crate::scene::WireSet,
    ) {
        let (view_rot, eye) = match edit_cam {
            Some(cam) => (cam.view_proj_rte(bounds), cam.eye()),
            None => {
                let c = self.tabs[i].scene.view_state.camera.borrow();
                (c.view_proj_rte(bounds), c.eye())
            }
        };
        (view_rot, eye, self.pane_wires(i, edit_cam, bounds))
    }

    /// Discrete snaps against the original geometry retained by STRETCH.
    /// These stationary reference wires are separate from the moving overlay:
    /// only endpoints/vertices/midpoints/etc. are eligible, so a nearest or
    /// tangent snap cannot pull the cursor continuously onto its old outline.
    pub(in crate::app) fn command_original_snap_hit(
        &self,
        i: usize,
        screen: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<crate::snap::SnapResult> {
        let originals = self.tabs[i]
            .active_cmd
            .as_ref()?
            .stretch_edit().map_or(&[][..], |c| c.preview_original_snap_wires());
        if originals.is_empty() {
            return None;
        }
        self.snapper
            .snap_discrete_preview(screen, originals, view_rot, eye, bounds)
            // Do not capture the STRETCH base point at zero displacement:
            // it would hold the moving cursor at its starting position.
            .filter(|hit| {
                self.point_input.last_point
                    .is_none_or(|base| (hit.world - base).length_squared() > 1e-16)
            })
    }

    /// Filters out handles on locked layers if the active command rejects them,
    /// reporting the dropped count to the command line.
    pub(in crate::app) fn filter_handles_reject_locked(
        &mut self,
        i: usize,
        handles: &mut Vec<Handle>,
    ) {
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_options().is_some_and(|c| c.selection_rejects_locked_layers()))
        {
            return;
        }
        let (kept, dropped): (Vec<Handle>, Vec<Handle>) = handles
            .drain(..)
            .partition(|h| !self.tabs[i].scene.is_layer_locked(*h));
        *handles = kept;
        if !dropped.is_empty() {
            let count = dropped.len();
            self.command_line.push_info(&if count == 1 {
                "1 was on a locked layer.".to_string()
            } else {
                format!("{count} were on a locked layer.")
            });
        }
    }

    pub(in crate::app) fn grip_edit_for_hit(
        &mut self,
        i: usize,
        handle: Handle,
        grip_id: usize,
        is_translate: bool,
        world: glam::DVec3,
    ) -> GripEdit {
        let axis = self.tabs[i]
            .selected_grip_handles
            .iter()
            .copied()
            .zip(self.tabs[i].selected_grips.iter())
            .find(|(owner, grip)| *owner == handle && grip.id == grip_id)
            .and_then(|(_, grip)| grip.axis);

        // A move-gizmo part moves its cloud alone, along its axis or plane.
        let gizmo_shape = self.tabs[i]
            .selected_grip_handles
            .iter()
            .copied()
            .zip(self.tabs[i].selected_grips.iter())
            .find(|(owner, grip)| *owner == handle && grip.id == grip_id)
            .map(|(_, grip)| grip.shape)
            .filter(|shape| {
                matches!(
                    shape,
                    crate::scene::model::object::GripShape::GizmoAxis(_)
                        | crate::scene::model::object::GripShape::GizmoPlane(_)
                )
            });
        if let Some(shape) = gizmo_shape {
            self.tabs[i].hot_grips.clear();
            let mut edit = GripEdit::single(handle, grip_id, true, world);
            edit.axis = axis;
            edit.gizmo = true;
            if let crate::scene::model::object::GripShape::GizmoPlane(k) = shape {
                let (a, b) = crate::scene::pick::grip::gizmo_plane_axes(k);
                edit.plane = Some(
                    crate::scene::pick::grip::gizmo_axis(a)
                        .cross(crate::scene::pick::grip::gizmo_axis(b)),
                );
            }
            return edit;
        }

        let targets = self.grip_drag_targets(i, handle, grip_id, world);

        if targets.is_empty() {
            let mut edit = GripEdit::single(handle, grip_id, is_translate, world);
            edit.axis = axis;
            return edit;
        }

        // An axis constraint belongs to a single grip. When several coincident
        // grips participate, let the common cursor delta drive all of them.
        let axis = (targets.len() == 1).then_some(axis).flatten();

        // A circle's quadrant grip edits its radius, as the grip menu's
        // Radius does: Dynamic Input shows and takes the radius.
        let radius = matches!(
            targets.as_slice(),
            [target] if !target.is_translate
                && (1..=4).contains(&target.grip_id)
                && matches!(
                    self.tabs[i].scene.session.document.get_entity(target.handle),
                    Some(document::EntityType::Circle(_))
                )
        );

        GripEdit {
            handle,
            grip_id,
            origin_world: world,
            last_world: world,
            mode: if radius {
                GripEditMode::Radius
            } else {
                GripEditMode::Stretch
            },
            axis,
            targets,
            rectangle_frame: None,
            plane: None,
            grab: None,
            gizmo: false,
        }
    }

    /// The grips that a drag of this grip moves: the hot ones when it is hot,
    /// otherwise every selected grip at the same point.
    fn grip_drag_targets(
        &mut self,
        i: usize,
        handle: Handle,
        grip_id: usize,
        world: glam::DVec3,
    ) -> Vec<GripTarget> {
        let clicked_is_hot = self.tabs[i].hot_grips.contains(&(handle, grip_id));

        let mut targets: Vec<GripTarget> = if clicked_is_hot {
            // Explicit hot grips keep their existing multi-grip behaviour.
            self.tabs[i]
                .selected_grip_handles
                .iter()
                .copied()
                .zip(self.tabs[i].selected_grips.iter())
                .filter(|(owner, grip)| self.tabs[i].hot_grips.contains(&(*owner, grip.id)))
                .filter(|(_, grip)| {
                    grip.id != crate::app::visibility::VIS_GRIP_ID
                        && grip.id != crate::app::visibility::TABLE_GRIP_ID
                        && grip.id != crate::app::visibility::LOOKUP_GRIP_ID
                        && !crate::app::block_actions::is_test_grip(grip.id)
                        && !crate::app::block_authoring_edit::is_editor_grip(grip.id)
                        && !crate::scene::assoc_array_grips::is_array_grip(grip.id)
                })
                .map(|(owner, grip)| GripTarget {
                    handle: owner,
                    grip_id: grip.id,
                    is_translate: grip.is_midpoint,
                    last_world: grip.world,
                })
                .collect()
        } else {
            // A normal click on coincident grips stretches all selected grips that
            // share the same geometric point. Use a tiny world-space tolerance:
            // visually-near grips caused by zoom must remain independent.
            self.tabs[i].hot_grips.clear();

            const COINCIDENT_GRIP_EPSILON: f64 = 1.0e-9;
            let epsilon_sq = COINCIDENT_GRIP_EPSILON * COINCIDENT_GRIP_EPSILON;

            self.tabs[i]
                .selected_grip_handles
                .iter()
                .copied()
                .zip(self.tabs[i].selected_grips.iter())
                .filter(|(_, grip)| {
                    grip.id != crate::app::visibility::VIS_GRIP_ID
                        && grip.id != crate::app::visibility::TABLE_GRIP_ID
                        && grip.id != crate::app::visibility::LOOKUP_GRIP_ID
                        && !crate::app::block_actions::is_test_grip(grip.id)
                        && !crate::app::block_authoring_edit::is_editor_grip(grip.id)
                        && !crate::scene::assoc_array_grips::is_array_grip(grip.id)
                })
                .filter(|(_, grip)| (grip.world - world).length_squared() <= epsilon_sq)
                .map(|(owner, grip)| GripTarget {
                    handle: owner,
                    grip_id: grip.id,
                    is_translate: grip.is_midpoint,
                    last_world: grip.world,
                })
                .collect()
        };

        // A midpoint/centre grip translates its whole entity. If that entity also
        // has coincident point grips, applying both would move it twice; one
        // translate target owns that entity in that case.
        let translate_handles: rustc_hash::FxHashSet<_> = targets
            .iter()
            .filter(|target| target.is_translate)
            .map(|target| target.handle)
            .collect();

        let mut used_translates = rustc_hash::FxHashSet::default();

        targets.retain(|target| {
            if translate_handles.contains(&target.handle) {
                target.is_translate && used_translates.insert(target.handle)
            } else {
                true
            }
        });
        targets
    }

    /// Whether a clicked grip at `grip` still holds the pointer: it does until
    /// the pointer first goes past the distance that hovers a grip. The hold
    /// is then over, so a short stretch can still be placed on the way back.
    pub(super) fn grip_still_held(
        &mut self,
        pointer: iced::Point,
        grip: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> bool {
        let ndc = view_rot.project_point3((grip - eye).as_vec3());
        let at = iced::Point::new(
            (ndc.x + 1.0) * 0.5 * bounds.width,
            (1.0 - ndc.y) * 0.5 * bounds.height,
        );
        let away = pointer.distance(at);
        self.grip_edit.grip_held &= away <= crate::scene::pick::grip::GRIP_THRESHOLD_PX;
        self.grip_edit.grip_left_start |= away > self.snapper.osnap_radius_px;
        self.grip_edit.grip_held
    }

    /// Start the drag of `edit`, picked up by a press at `press`.
    pub(in crate::app) fn engage_grip(&mut self, i: usize, edit: GripEdit, press: iced::Point) {
        // The click moves nothing, so the values start from the grip itself:
        // the press is up to a grip's size beside it.
        self.tabs[i].last_cursor_world = edit.origin_world;
        self.tabs[i].active_grip = Some(edit);
        self.grip_edit.grip_ctrl_cycle = None;
        self.grip_edit.grip_engage_press = Some(press);
        self.grip_edit.grip_held = true;
        self.grip_edit.grip_left_start = false;
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .clear_left_selection_gesture();

        // A grip edit is not a CAD command, so explicitly seed the shared
        // dynamic-input fields for the newly engaged grip.
        self.sync_dyn_fields();
    }

    /// The pane under the cursor, `vp_size` being the whole canvas: its
    /// rectangle there, and its camera when it is a floating viewport.
    pub(super) fn pane_frame(
        &self,
        i: usize,
        vp_size: (f32, f32),
    ) -> (iced::Rectangle, Option<crate::scene::view::camera::Camera>) {
        let scene = &self.tabs[i].scene;
        match scene.viewport_edit_frame(vp_size) {
            Some((cam, full)) => (full, Some(cam)),
            None => (scene.active_model_tile_bounds(vp_size.0, vp_size.1), None),
        }
    }

    /// The wires a pane shows: those of the floating viewport `edit_cam`
    /// belongs to, or of the current space.
    pub(super) fn pane_wires(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> scene::WireSet {
        let scene = &self.tabs[i].scene;
        match (edit_cam, scene.session.active_viewport) {
            (Some(_), Some(viewport)) => scene.model_wires_for_viewport_arc(viewport, bounds.height),
            _ => scene.hit_test_wires(),
        }
    }

    /// How a pane shows the model: its view, its eye and the step of the
    /// visible grid.
    pub(super) fn pane_projection(
        &self,
        i: usize,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> (glam::Mat4, glam::DVec3, f32) {
        let [gx, gy] = self.drafting_settings.spacing.grid.map(|step| step as f32);
        let adaptive = self.prefs.grid_adaptive;
        let project = |cam: &crate::scene::view::camera::Camera| {
            let (sx, sy) = crate::ui::overlay::compute_grid_steps(
                gx, gy, cam.distance, cam.fov_y, bounds, adaptive,
            );
            (cam.view_proj_rte(bounds), cam.eye(), sx.max(sy))
        };
        match edit_cam {
            Some(cam) => project(cam),
            None => project(&self.tabs[i].scene.view_state.camera.borrow()),
        }
    }

    /// The grip of the selection under the pane point `p`: its index, its id,
    /// whether it moves the whole object, and its world position.
    pub(super) fn selected_grip_under(
        &self,
        i: usize,
        p: Point,
        bounds: iced::Rectangle,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
    ) -> Option<(usize, usize, bool, glam::DVec3)> {
        // In-viewport grips are model-space; project them with the
        // viewport camera so they hit-test where the GPU draws
        // them. Paper-space entities use the 2-D paper transform;
        // the model tab uses the model camera.
        if let Some(cam) = edit_cam {
            return find_hit_grip_rte(
                p,
                &self.tabs[i].selected_grips,
                cam.view_proj_rte(bounds),
                cam.eye(),
                bounds,
            );
        }
        let cam = self.tabs[i].scene.view_state.camera.borrow();
        if self.tabs[i].scene.session.current_layout == "Model" {
            return find_hit_grip(p, &self.tabs[i].selected_grips, &cam, bounds);
        }
        let aspect = if bounds.height > 0.0 { bounds.width / bounds.height } else { 1.0 };
        let half_h = cam.ortho_size();
        let half_w = half_h * aspect;
        find_hit_grip_paper(
            p,
            &self.tabs[i].selected_grips,
            cam.target.x as f32,
            cam.target.y as f32,
            half_w,
            half_h,
            bounds,
        )
    }

    /// The grip of the selection under the canvas point `p`.
    fn hovered_selected_grip(&self, i: usize, p: Point) -> Option<(usize, usize, bool, glam::DVec3)> {
        let vp_size = self.tabs[i].scene.selection.borrow().view.vp_size;
        if self.tabs[i].active_block_edit_session().is_some()
            && self.tabs[i].selected_authoring.is_some()
        {
            let canvas = iced::Rectangle::new(Point::ORIGIN, iced::Size::new(vp_size.0, vp_size.1));
            return self.authoring_grip_hit(p, canvas);
        }
        // With the model split into tiles the grips are drawn in the
        // active tile: test them there, as a click does. In-viewport grips
        // are model-space, in the viewport's own rect.
        let (pane, edit_cam) = self.pane_frame(i, vp_size);
        let local = Point::new(p.x - pane.x, p.y - pane.y);
        let bounds = iced::Rectangle::new(Point::ORIGIN, pane.size());
        self.selected_grip_under(i, local, bounds, &edit_cam)
    }

    /// Opens the menu of a grip that the cursor has rested on.
    fn open_hovered_grip_popup(&mut self, i: usize, handle: Handle, grip_id: usize, p: Point) {
        const HOVER_OPEN_MS: u128 = 1_000;
        // Open popup once dwell crosses the threshold. The visibility
        // grip has its own click-to-open dropdown, so it gets no
        // hover grip-menu. A group's centre grip only moves the whole
        // group: its owner is just the first member, whose own menu
        // (a polyline's Add / Remove Vertex) does not apply.
        if self.grip_edit.grip_popup.is_none()
            && grip_id != crate::scene::GROUP_GRIP_ID
            && grip_id != crate::app::visibility::VIS_GRIP_ID
            && grip_id != crate::app::visibility::TABLE_GRIP_ID
            && grip_id != crate::app::visibility::LOOKUP_GRIP_ID
            && !crate::app::block_actions::is_test_grip(grip_id)
            && !crate::app::block_authoring_edit::is_editor_grip(grip_id)
            && self
                .grip_edit.grip_hover
                .as_ref()
                .is_some_and(|h| h.started.elapsed().as_millis() >= HOVER_OPEN_MS)
        {
            let entity_opt = self.tabs[i].scene.session.document.get_entity(handle);
            if let Some(e) = entity_opt {
                use crate::entities::traits::EntityTypeOps;
                let items = e.grip_menu(grip_id);
                if !items.is_empty() {
                    let selected = items
                        .iter()
                        .position(|item| item.label.starts_with('✓'))
                        .unwrap_or(0);
                    self.grip_edit.grip_popup = Some(crate::app::GripPopup {
                        handle,
                        grip_id,
                        anchor: p,
                        items,
                        selected,
                        pinned: false,
                    });
                }
            }
        }
    }

    pub(in crate::app) fn update_grip_hover(&mut self, i: usize, p: iced::Point) {
        const POPUP_DISMISS_PX: f32 = 80.0;
        // API v11: plugin-declared custom grips hover-highlight through the
        // same pipeline — and, per the always-visible policy, they hover
        // without any selection. No hover while any drag (built-in or
        // custom) or command runs.
        #[cfg(not(target_arch = "wasm32"))]
        if self.tabs[i].active_plugin_grip.is_some()
            || self.tabs[i].active_grip.is_some()
            || self.tabs[i].active_cmd.is_some()
        {
            self.plugins.plugin_grip_hover = None;
        } else {
            self.plugins.plugin_grip_hover = self.hit_plugin_grip(i, p).map(|candidate| {
                crate::plugin::grip_points::PluginGripHover {
                    plugin: candidate.plugin,
                    grip_id: candidate.grip_id,
                }
            });
        }
        if self.tabs[i].active_cmd.is_some()
            || self.tabs[i].active_grip.is_some()
            || self.tabs[i].selected_grips.is_empty()
        {
            self.grip_edit.grip_hover = None;
            self.grip_edit.grip_popup = None;
            return;
        }
        match self.hovered_selected_grip(i, p) {
            Some((grip_index, grip_id, _, _)) => {
                let Some(&handle) = self.tabs[i].selected_grip_handles.get(grip_index) else {
                    self.grip_edit.grip_hover = None;
                    self.grip_edit.grip_popup = None;
                    return;
                };
                let same = self.grip_edit.grip_hover.as_ref().is_some_and(|h| {
                    h.document == self.tabs[i].id && h.handle == handle && h.grip_id == grip_id
                });
                if !same {
                    self.grip_edit.grip_hover = Some(crate::app::GripHover {
                        document: self.tabs[i].id,
                        handle,
                        grip_id,
                        screen: p,
                        started: iced::time::Instant::now(),
                    });
                    if !self.grip_edit.grip_popup.as_ref().is_some_and(|popup| popup.pinned) {
                        self.grip_edit.grip_popup = None;
                    }
                } else if let Some(h) = self.grip_edit.grip_hover.as_mut() {
                    h.screen = p;
                }
                self.open_hovered_grip_popup(i, handle, grip_id, p);
            }
            None => {
                self.grip_edit.grip_hover = None;
                if let Some(popup) = self.grip_edit.grip_popup.as_ref().filter(|popup| !popup.pinned) {
                    let dx = p.x - popup.anchor.x;
                    let dy = p.y - popup.anchor.y;
                    if (dx * dx + dy * dy).sqrt() > POPUP_DISMISS_PX {
                        self.grip_edit.grip_popup = None;
                    }
                }
            }
        }
    }
}
