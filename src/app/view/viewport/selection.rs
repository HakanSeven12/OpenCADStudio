//! The overlay over the viewport: grips, tracking marks, the UCS icon,
//! constraint and authoring marks, and the crosshair.

use super::*;
use crate::modules::draw::modify::block_edit::BlockEditSession;
use crate::scene::model::object::{GripDef, GripShape};
use crate::scene::pick::grip::ScreenGrip;
use document::Handle;
use iced::Point;

/// A selected object's grip on screen, for the frames drawn through them.
type OwnedGrip = (Handle, Point, GripShape);

/// The selected objects' grips and the frames that go with them.
#[derive(Default)]
struct SelectedGrips {
    markers: Vec<crate::ui::overlay::GripMarker>,
    group_boxes: Vec<Vec<Point>>,
    owned: Vec<OwnedGrip>,
    /// From where a dragged grip started to the cursor.
    rubber: Option<(Point, Point)>,
}

/// Overlays project through the active tile's camera, so
/// they must use the active tile's screen rectangle (with
/// its canvas offset) — not the whole canvas — or they
/// land in the wrong place in a tiled layout.
/// Inside a floating viewport the pane is the viewport's own
/// rect + camera; otherwise the active model tile.
struct GripView<'t> {
    tab: &'t DocumentTab,
    is_paper: bool,
    vp_size: (f32, f32),
    edit_frame: Option<(crate::scene::view::camera::Camera, iced::Rectangle)>,
    bounds: iced::Rectangle,
}

impl<'t> GripView<'t> {
    fn new(tab: &'t DocumentTab, is_paper: bool, (vw, vh): (f32, f32)) -> Self {
        let edit_frame = tab.scene.viewport_edit_frame((vw, vh));
        let bounds = match &edit_frame {
            Some((_, full)) => *full,
            None => tab.scene.active_model_tile_bounds(vw, vh),
        };
        Self { tab, is_paper, vp_size: (vw, vh), edit_frame, bounds }
    }

    /// In-viewport grips are model-space; project them with the
    /// viewport camera so they sit on the wire the GPU draws.
    /// Paper entities use the 2-D paper transform; the model tab
    /// uses the model camera.
    fn project(&self, list: &[GripDef]) -> Vec<ScreenGrip> {
        let Self { tab, is_paper, vp_size: (vw, vh), ref edit_frame, bounds } = *self;
        if let Some((cam, _)) = edit_frame {
            grips_to_screen_rte(list, cam.view_proj_rte(bounds), cam.eye(), bounds)
        } else if is_paper {
            let cam = tab.scene.view_state.camera.borrow();
            let aspect = if vh > 0.0 { vw / vh } else { 1.0 };
            let half_h = cam.ortho_size();
            let half_w = half_h * aspect;
            let tx = cam.target.x as f32;
            let ty = cam.target.y as f32;
            drop(cam);
            grips_to_screen_paper(list, tx, ty, half_w, half_h, bounds)
        } else {
            let cam = tab.scene.view_state.camera.borrow();
            grips_to_screen(list, &cam, bounds)
        }
    }
}

/// The camera, eye and rectangle world points are drawn with.
#[derive(Clone, Copy)]
struct PaneProjection {
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
}

impl PaneProjection {
    /// The active pane's camera and rect (canvas offset included), matching
    /// the grips and the UCS icon.
    fn active(tab: &DocumentTab, (vw, vh): (f32, f32), vp_bounds: iced::Rectangle) -> Self {
        if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame((vw, vh)) {
            Self { view_rot: vp_cam.view_proj_rte(full), eye: vp_cam.eye(), bounds: full }
        } else {
            let cam = tab.scene.view_state.camera.borrow();
            Self { view_rot: cam.view_proj_rte(vp_bounds), eye: cam.eye(), bounds: vp_bounds }
        }
    }

    fn point(&self, w: glam::DVec3) -> Point {
        let ob = self.bounds;
        let ndc = self.view_rot.project_point3((w - self.eye).as_vec3());
        Point::new(
            ob.x + (ndc.x + 1.0) * 0.5 * ob.width,
            ob.y + (1.0 - ndc.y) * 0.5 * ob.height,
        )
    }

    /// Project a *ray* using a screen-space baseline long enough to
    /// survive f32 pixel rounding. Projecting base + one world unit can
    /// produce a subpixel delta at low zoom: normalizing that delta in
    /// the overlay magnifies the rounding error into a visibly wandering
    /// guide, even when the acquired world-space ray is fixed.
    fn ray(&self, origin: glam::DVec3, dir: glam::DVec3) -> Option<(Point, Point)> {
        let b = self.point(origin);
        if !b.x.is_finite() || !b.y.is_finite() {
            return None;
        }
        let unit = dir.try_normalize()?;
        let mut distance = 1.0_f64;
        for _ in 0..24 {
            let tip = self.point(origin + unit * distance);
            let length = (tip.x - b.x).hypot(tip.y - b.y);
            if length.is_finite() && length >= 64.0 {
                return Some((b, tip));
            }
            distance *= 2.0;
        }
        None
    }
}

/// OST tracking points → screen positions, projected relative-to-eye
/// so they stay precise at UTM-scale coordinates (the full
/// view-projection cancels catastrophically in f32). Must project
/// through the active pane's camera at its rect (canvas offset
/// included) — like the grips and UCS icon above — or the marker
/// lands in the wrong place (tiled layout) or off-screen (floating
/// viewport). Without the `ob.x/ob.y` offset it silently vanishes.
struct TrackingMarks {
    snap_ext_base: Option<Point>,
    snap_ext_dir: Option<Point>,
    ost_points: Vec<crate::ui::overlay::OstTrackPoint>,
    otrack_lines: Vec<(Point, Point)>,
    parallel_ref_marker: Option<Point>,
    centre_cue: Option<Point>,
}

impl OpenCADStudio {
    /// Everything the selection canvas draws over the viewport.
    pub(super) fn selection_overlay_layer<'a>(
        &'a self,
        i: usize,
        tab: &'a DocumentTab,
        is_paper: bool,
        viewcube_visible: bool,
    ) -> Element<'a, Message> {
        // Hold a single `Ref<'_, SelectionState>` for the whole overlay
        // block. The `vp_size` and `last_move_pos` reads below become
        // field accesses on `sel_ref` (no redundant `borrow()`s), and
        // the final widget call takes `Rc::clone(&selection)` — a counter
        // bump per frame instead of a deep `SelectionState` clone.
        // `sel_ref` is a borrowed view for field reads; the widget owns
        // the Rc clone. No `selection` mutation occurs inside this block.
        let sel_ref = tab.scene.selection.borrow();
        let is_active_tab = i == self.active_tab;
        let snap_info = is_active_tab
            .then(|| tab.snap_result.map(|s| (s.screen, s.snap_type)))
            .flatten();
        let snap_ext_base = is_active_tab
            .then(|| tab.snap_result.and_then(|s| s.extension_base))
            .flatten();
        let snap_ext_base2 = is_active_tab
            .then(|| tab.snap_result.and_then(|s| s.extension_base2))
            .flatten();

        // The box a table cell is typed in has no grips on it.
        let show_grips = tab.scene.table_edit.table_cell_editing.is_none()
            && (tab.active_cmd.is_none()
                || tab
                    .active_cmd
                    .as_ref()
                    .is_some_and(|cmd| cmd.name() == "STRETCH"));

        let (vw, vh) = sel_ref.view.vp_size;
        let mut grips = if show_grips && !tab.selected_grips.is_empty() {
            self.selected_grips(tab, is_paper, (vw, vh))
        } else {
            SelectedGrips::default()
        };
        #[cfg(not(target_arch = "wasm32"))]
        self.push_plugin_grips(i, tab, &mut grips.markers);
        self.push_vertex_marks(i, tab, show_grips, &mut grips.markers);
        let control_polygons = control_polygons(tab, &grips.owned);
        let grip_clip = if grips.markers.is_empty() {
            None
        } else {
            Some(
                tab.scene
                    .viewport_edit_frame((vw, vh))
                    .map(|(_, bounds)| bounds)
                    .unwrap_or_else(|| tab.scene.active_model_tile_bounds(vw, vh)),
            )
        };

        // Active tile rectangle (canvas-offset included) so grid / UCS
        // icon / crosshair project through the active pane's camera at
        // the correct place and scale.
        let vp_bounds = tab.scene.active_model_tile_bounds(vw, vh);
        let ucs_icons = self.ucs_icons(tab, is_paper, (vw, vh));

        let drafting_alignment_active = self.snapper.alignment_active()
            || (tab.active_grip.is_some() && (self.prefs.polar || self.effective_ortho_mode()));
        let otrack_proj = drafting_alignment_active
            .then(|| PaneProjection::active(tab, (vw, vh), vp_bounds));
        let marks = self.tracking_marks(tab, otrack_proj, snap_ext_base);

        // Model-space pane dividers (none in paper / single-pane layouts).
        let dividers = if !is_paper {
            tab.scene.model_pane_dividers(vw, vh)
        } else {
            vec![]
        };
        let (pane_move_rect, pane_drop_rect) = self.pane_move_rects(tab, is_paper);

        // VPHIGHLIGHT: faint outline of the Model viewport under the
        // pointer (only with several viewports; none while it is away).
        let pane_hover = if is_paper {
            None
        } else {
            self.model_viewport_outline(tab)
        };
        let hover_locked = tab
            .scene
            .highlights.hover_highlight
            .map(|h| tab.scene.is_layer_locked(h))
            .unwrap_or(false);
        let (constraint_glyphs, constraint_glyph_selected) =
            self.constraint_glyphs(tab, is_paper, (vw, vh));
        crate::ui::overlay::selection_overlay(crate::ui::overlay::SelectionCanvas {
            selection: std::rc::Rc::clone(&tab.scene.selection),
            snap: snap_info,
            snap_ext_base: marks.snap_ext_base,
            snap_ext_base2,
            snap_ext_dir: marks.snap_ext_dir,
            grips: grips.markers,
            control_polygons,
            grip_rubber: grips.rubber,
            group_boxes: grips.group_boxes,
            grip_clip,
            ucs_icons,
            ost_points: marks.ost_points,
            otrack_lines: marks.otrack_lines,
            parallel_ref_marker: marks.parallel_ref_marker,
            centre_cue: marks.centre_cue,
            cleanup_markers: self.cleanup_markers(i, tab, (vw, vh), vp_bounds),
            // ViewCube hover region matches the drawn cube — gone when hidden.
            show_viewcube: !is_paper && viewcube_visible,
            dividers,
            pane_move_rect,
            pane_drop_rect,
            pane_hover,
            nav: nav_cursor(tab),
            suppressed: self.ribbon.open_dropdown.is_some()
                || (self.mtext_editor.is_some() && tab.active_cmd.is_none()),
            hover_locked,
            crosshair_bg: crosshair_background(tab, is_paper),
            crosshair: self.crosshair_options(tab, is_paper, (vw, vh), vp_bounds),
            // MATCHPROP paints properties onto destinations; it gets the
            // paintbrush cursor instead of the crosshair.
            show_match_brush: tab.active_cmd
                .as_ref()
                .is_some_and(|c| c.name() == "MATCHPROP"),
            selection_visual: self.selection_visuals(),
            constraint_glyphs,
            constraint_glyph_selected,
            constraint_glyph_tooltip: self.constraint_ui.constraint_glyph_tooltip
                .map(|kind| crate::t!(kind.label()).into_owned()),
            constraint_cursor_badge: constraint_cursor_badge(tab, is_paper),
            authoring_visibility: authoring_visibility(tab, vp_bounds),
            authoring_points: authoring_points(tab, vp_bounds),
            authoring_dimensions: self.authoring_dimensions(tab, vp_bounds),
            authoring_visual: crate::ui::overlay::authoring::AuthoringVisualOptions::new(
                &self.prefs.block_editor,
                &tab.scene.session.document,
                crosshair_background(tab, is_paper),
            ),
            authoring_feedback: self.block_feedback(vp_bounds),
        })
    }

    /// The selected objects' grips with the frames drawn through them.
    fn selected_grips(&self, tab: &DocumentTab, is_paper: bool, vp_size: (f32, f32)) -> SelectedGrips {
        let view = GripView::new(tab, is_paper, vp_size);
        let bounds = view.bounds;
        let sel_h = tab.selected_handle;
        // Mark the Properties panel's current point grip hot.
        let current_vertex_grip: Option<usize> = tab
            .properties
            .prop_vertex_indicator_active
            .then_some(sel_h)
            .flatten()
            .and_then(|h| {
                let indexed = matches!(
                    tab.scene.session.document.get_entity(h),
                    Some(
                        document::EntityType::LwPolyline(_)
                            | document::EntityType::Polyline2D(_)
                            | document::EntityType::Polyline3D(_)
                            | document::EntityType::Spline(_)
                            | document::EntityType::Face3D(_)
                            | document::EntityType::PolygonMesh(_)
                    )
                );
                indexed.then_some(tab.properties.prop_vertex)
            });
        let (screen_grips, rubber) = selected_screen_grips(&view);
        // Pre-size: collect() from capacity 0 reallocates by
        // doubling on every frame grips are shown.
        let mut owned = Vec::with_capacity(screen_grips.len());
        owned.extend(
            screen_grips
                .iter()
                .enumerate()
                .filter_map(|(index, (_, screen, _, shape, _))| {
                    Some((*tab.selected_grip_handles.get(index)?, *screen, *shape))
                }),
        );
        // GROUPDISPLAYMODE 2: each group box's four corners on screen.
        let mut boxes: Vec<Vec<iced::Point>> = tab
            .group_boxes
            .iter()
            .map(|[min, max]| {
                let z = (min.z + max.z) * 0.5;
                let corners: Vec<crate::scene::model::object::GripDef> = [
                    (min.x, min.y),
                    (max.x, min.y),
                    (max.x, max.y),
                    (min.x, max.y),
                ]
                .into_iter()
                .map(|(x, y)| {
                    crate::entities::common::square_grip(0, glam::DVec3::new(x, y, z))
                })
                .collect();
                view.project(&corners).into_iter().map(|grip| grip.1).collect()
            })
            .collect();
        boxes.extend(mtext_frame(&view));
        let crowded = crowded_midpoints(&screen_grips);
        let mut markers: Vec<crate::ui::overlay::GripMarker> =
            Vec::with_capacity(screen_grips.len());
        markers.extend(
            screen_grips
                .into_iter()
            .enumerate()
            .filter(|(index, (_, screen, _, _, _))| {
                !crowded.get(*index).copied().unwrap_or(false)
                    && screen.x.is_finite()
                    && screen.y.is_finite()
                    && screen.x >= -bounds.width
                    && screen.x <= bounds.width * 2.0
                    && screen.y >= -bounds.height
                    && screen.y <= bounds.height * 2.0
            })
            .map(|(index, (grip_id, screen, _is_midpoint, shape, dir))| {
                let owner = tab.selected_grip_handles.get(index).copied();
                let is_hot = owner.is_some_and(|handle| {
                    tab.hot_grips.contains(&(handle, grip_id))
                        || tab.active_grip.as_ref().is_some_and(|edit| {
                            edit.targets.iter().any(|target| {
                                target.handle == handle && target.grip_id == grip_id
                            })
                        })
                        || (Some(handle) == sel_h
                            && Some(grip_id) == current_vertex_grip)
                });
                let is_hovered = owner.is_some_and(|handle| {
                    self.grip_edit.grip_hover.as_ref().is_some_and(|hover| {
                        hover.handle == handle && hover.grip_id == grip_id
                    }) || (self.grip_edit.grip_held
                        && tab.active_grip.as_ref().is_some_and(|edit| {
                            edit.handle == handle && edit.grip_id == grip_id
                        }))
                });
                crate::ui::overlay::GripMarker {
                    pos: screen,
                    shape,
                    is_hot,
                    is_hovered,
                    dir,
                    is_plugin: false,
                    is_authoring: crate::app::block_authoring_edit::is_editor_grip(
                        grip_id,
                    ),
                    is_dynamic: crate::app::block_actions::is_test_grip(grip_id)
                        || grip_id == crate::app::visibility::VIS_GRIP_ID,
                    is_filled: grip_id == crate::scene::GROUP_GRIP_ID,
                }
            }),
        );
        // End and vertex grips draw over midpoint grips.
        markers.sort_by_key(|m| m.shape != crate::scene::model::object::GripShape::Rectangle);
        SelectedGrips { markers, group_boxes: boxes, owned, rubber }
    }

    /// API v11: plugin-declared custom grips render in the same overlay
    /// layer with native grip paint (always-visible display state of a
    /// live declaring plugin; hover highlighting through the same
    /// pipeline; the dragged grip is hot). Culling is the per-tab
    /// uniform grid's view-rect query, not a scan of every grip.
    #[cfg(not(target_arch = "wasm32"))]
    fn push_plugin_grips(
        &self,
        i: usize,
        tab: &DocumentTab,
        grips: &mut Vec<crate::ui::overlay::GripMarker>,
    ) {
        if tab.plugin_grips.is_empty() {
            return;
        }
        for (candidate, screen) in self.plugin_grips_in_view(i) {
            grips.push(crate::ui::overlay::GripMarker {
                pos: screen,
                shape: candidate.shape,
                is_hot: tab.active_plugin_grip.as_ref().is_some_and(|active| {
                    active.plugin == candidate.plugin
                        && active.grip_id == candidate.grip_id
                }),
                is_hovered: self.plugins.plugin_grip_hover.as_ref().is_some_and(|hover| {
                    hover.plugin == candidate.plugin
                        && hover.grip_id == candidate.grip_id
                }) || (self.grip_edit.grip_held
                    && tab.active_plugin_grip.as_ref().is_some_and(|active| {
                        active.plugin == candidate.plugin
                            && active.grip_id == candidate.grip_id
                    })),
                dir: None,
                is_plugin: true,
                is_authoring: false,
                is_dynamic: false,
                is_filled: false,
            });
        }
    }

    /// Vertices shown as grips whose object need not be selected.
    fn push_vertex_marks(
        &self,
        i: usize,
        tab: &DocumentTab,
        show_grips: bool,
        grips: &mut Vec<crate::ui::overlay::GripMarker>,
    ) {
        // The vertex Tab lit, whose object need not be selected: a click
        // there takes it, so it shows as a hot grip.
        if let Some(vertex) = self.lit_cycle_vertex(i).filter(|vertex| show_grips && vertex.part.is_none()) {
            grips.push(crate::ui::overlay::GripMarker {
                pos: vertex.screen,
                shape: crate::scene::model::object::GripShape::Square,
                is_hot: true,
                is_hovered: false,
                dir: None,
                is_plugin: false,
                is_authoring: false,
                is_dynamic: false,
                is_filled: false,
            });
        }
        // The picked vertices of solids, meshes and polylines, and the one
        // a held Ctrl shows.
        let marks = if tab.active_grip.is_none() { tab.scene.sub_vertex_marks() } else { Vec::new() };
        if !marks.is_empty() {
            let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
            let bounds = tab.scene.active_model_tile_bounds(vw, vh);
            let list: Vec<crate::scene::model::object::GripDef> =
                marks.iter().map(|(at, _)| crate::entities::common::square_grip(0, *at)).collect();
            let cam = tab.scene.view_state.camera.borrow();
            for (grip, (_, hovered)) in grips_to_screen(&list, &cam, bounds).into_iter().zip(&marks) {
                grips.push(crate::ui::overlay::GripMarker {
                    pos: grip.1,
                    shape: crate::scene::model::object::GripShape::Square,
                    is_hot: false,
                    is_hovered: *hovered,
                    dir: None,
                    is_plugin: false,
                    is_authoring: false,
                    is_dynamic: false,
                    is_filled: true,
                });
            }
        }
    }

    /// The UCS icon shows the active pane's UCS tripod: the model view, or
    /// (inside a floating viewport) projected through the viewport camera
    /// at the viewport's rect so it tracks the in-viewport UCS.
    /// Rotation-only projection (view_proj_rte): the icon shows axis
    /// DIRECTIONS only, so the full view_proj's huge UTM translation would
    /// cancel catastrophically in f32 and make the tripod jitter.
    fn ucs_icons(
        &self,
        tab: &DocumentTab,
        is_paper: bool,
        (vw, vh): (f32, f32),
    ) -> Vec<crate::ui::overlay::UcsIconParams> {
        if !self.prefs.show_ucs_icon
            || tab.active_block_edit_session().is_some()
            || implausible_vp_size((vw, vh), self.win_size)
        {
            vec![]
        } else if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame((vw, vh)) {
            let (_, ux, uy, uz) = tab.ucs_xform().axes();
            let origin_screen = self
                .prefs.ucs_icon_at_origin
                .then(|| {
                    vp_cam
                        .project(tab.ucs_origin_world(), full)
                        .map(|p| iced::Point::new(full.x + p.x, full.y + p.y))
                })
                .flatten();
            vec![crate::ui::overlay::UcsIconParams {
                view_proj: vp_cam.view_proj_rte(full),
                bounds: full,
                canvas: (vw, vh),
                axes: (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()),
                origin_screen,
                hover: self.ucs_icon_ui.ucs_icon_hover,
                selected: self.ucs_icon_ui.ucs_icon_selected,
            }]
        } else if !is_paper {
            // One icon per Model pane — each at its own UCS origin, projected
            // through that pane's camera at its pane rect. Only the active
            // pane carries the interactive hover / selected grips.
            let (_, ux, uy, uz) = tab.ucs_xform().axes();
            let origin_w = tab.ucs_origin_world();
            let active = tab.scene.view_state.active_model_tile.get();
            let live = tab.scene.view_state.camera.borrow().clone();
            tab.scene
                .view_state.model_tiles
                .borrow()
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let b = iced::Rectangle {
                        x: t.rect.x * vw,
                        y: t.rect.y * vh,
                        width: (t.rect.width * vw).max(1.0),
                        height: (t.rect.height * vh).max(1.0),
                    };
                    let cam = if i == active {
                        live.clone()
                    } else {
                        t.camera.clone()
                    };
                    let origin_screen = self
                        .prefs.ucs_icon_at_origin
                        .then(|| {
                            cam.project(origin_w, b)
                                .map(|p| iced::Point::new(b.x + p.x, b.y + p.y))
                        })
                        .flatten();
                    crate::ui::overlay::UcsIconParams {
                        view_proj: cam.view_proj_rte(b),
                        bounds: b,
                        canvas: (vw, vh),
                        axes: (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()),
                        origin_screen,
                        hover: i == active && self.ucs_icon_ui.ucs_icon_hover,
                        selected: i == active && self.ucs_icon_ui.ucs_icon_selected,
                    }
                })
                .collect()
        } else {
            vec![]
        }
    }

    /// The tracking marks; `otrack_proj` is `None` while no alignment runs.
    fn tracking_marks(
        &self,
        tab: &DocumentTab,
        otrack_proj: Option<PaneProjection>,
        snap_ext_base: Option<Point>,
    ) -> TrackingMarks {
        // Draw the Extension start at the actual acquired *world* point,
        // projected through the same camera/rect as the entity and guides.
        // The snap engine's screen-space base is only pane-local and can
        // differ from the final canvas coordinates used by the overlay.
        // Keep that older value as a fallback for snaps without origin.
        let snap_ext_base = tab
            .snap_result
            .filter(|hit| hit.snap_type == crate::snap::SnapType::Extension)
            .and_then(|hit| hit.extension_origin)
            .and_then(|origin| {
                let pane = otrack_proj?;
                let pixel = pane.point(origin);
                (pixel.x.is_finite() && pixel.y.is_finite()).then_some(pixel)
            })
            .or(snap_ext_base);
        // OSNAP Extension is also active with F11 / OTRACK turned off.
        // Give its marker the actual acquired geometric direction instead
        // of reconstructing a new ray from the moving snap cursor.
        let snap_ext_dir: Option<iced::Point> = tab
            .snap_result
            .filter(|hit| hit.snap_type == crate::snap::SnapType::Extension)
            .and_then(|hit| hit.extension_origin.zip(hit.extension_dir))
            .and_then(|(origin, dir)| {
                let pane = otrack_proj?;
                let (base, tip) = pane.ray(origin, dir)?;
                Some(iced::Point::new(tip.x - base.x, tip.y - base.y))
            });
        let mut ost_points: Vec<crate::ui::overlay::OstTrackPoint> =
            if let Some(pane) = otrack_proj {
                self.snapper
                    .tracking_points
                    .iter()
                    .enumerate()
                    .filter_map(|(index, &wp)| {
                        let s = pane.point(wp);
                        let temporary = self
                            .snapper
                            .tracking_temp
                            .get(index)
                            .copied()
                            .unwrap_or(false);
                        (s.x.is_finite() && s.y.is_finite()).then_some(
                            crate::ui::overlay::OstTrackPoint {
                                screen: s,
                                temporary,
                                evicted: false,
                            },
                        )
                    })
                    .collect()
            } else {
                vec![]
            };
        // The point evicted by the 7-point cap stays visible briefly so
        // the user can see that an acquisition was dropped.
        if let (Some(pane), Some(wp)) =
            (otrack_proj, self.snapper.tracking_evicted)
        {
            let s = pane.point(wp);
            if s.x.is_finite() && s.y.is_finite() {
                ost_points.push(crate::ui::overlay::OstTrackPoint {
                    screen: s,
                    temporary: false,
                    evicted: true,
                });
            }
        }
        // The active alignment vector: a dashed guide from the acquired
        // tracking point through the locked cursor, so the user sees the
        // extension / tracking line they are snapped to (#219).
        // An intersection lock is the meeting of two tracking vectors, so
        // both are drawn — one guide alone hides what the point is (#1313).
        let otrack_lines: Vec<(iced::Point, iced::Point)> = match otrack_proj {
            Some(pane) => {
                self.otrack.otrack_active
                    .into_iter()
                    .chain(self.otrack.otrack_cross)
                    .filter_map(|(base, dir)| {
                        // Draw the acquired geometrical ray, not the line
                        // from its origin to the moving cursor. The latter
                        // rotates slightly as the pointer moves away from
                        // the exact ray, making the Extension guide appear
                        // to slide across its acquired endpoint.
                        pane.ray(base, dir)
                    })
                    .collect()
            }
            None => vec![],
        };
        // The acquired Parallel-snap reference, marked on its line (#277).
        let parallel_ref_marker: Option<iced::Point> =
            match (otrack_proj, self.snapper.parallel_ref) {
                (Some(pane), Some((_, pt))) => {
                    let s = pane.point(pt);
                    (s.x.is_finite() && s.y.is_finite()).then_some(s)
                }
                _ => None,
            };

        // The centre of the circle, arc or closed shape last hovered at a
        // point prompt (#311), unless the snap marker already sits on it.
        let centre_cue: Option<iced::Point> = match (otrack_proj, self.snapper.centre_cue) {
            (Some(pane), Some((centre, _))) if tab.active_cmd.is_some() => {
                let s = pane.point(centre);
                let on_marker = tab.snap_result.is_some_and(|hit| {
                    matches!(
                        hit.snap_type,
                        crate::snap::SnapType::Center | crate::snap::SnapType::GeometricCenter
                    ) && hit.world.distance(centre) < 1e-9
                });
                (s.x.is_finite() && s.y.is_finite() && !on_marker).then_some(s)
            }
            _ => None,
        };
        TrackingMarks {
            snap_ext_base,
            snap_ext_dir,
            ost_points,
            otrack_lines,
            parallel_ref_marker,
            centre_cue,
        }
    }

    /// The marks of Geometry Cleanup and of a hatch boundary's gaps.
    fn cleanup_markers(
        &self,
        i: usize,
        tab: &DocumentTab,
        vp_size: (f32, f32),
        vp_bounds: iced::Rectangle,
    ) -> Vec<crate::ui::overlay::CleanupMarker> {
        self.geometry_cleanup_markers(i)
            .into_iter()
            .map(|(index, pos)| crate::ui::overlay::CleanupMarker {
                pos,
                active: self.palettes.geometry_cleanup.menu == Some(index)
                    || self.palettes.geometry_cleanup.picked == Some(index),
            })
            .chain(self.hatch_gap_markers(i, tab, vp_size, vp_bounds))
            .collect()
    }

    /// The constraint glyphs on screen and which of them is picked.
    fn constraint_glyphs(
        &self,
        tab: &DocumentTab,
        is_paper: bool,
        vp_size: (f32, f32),
    ) -> (
        std::sync::Arc<[crate::scene::parametric_constraints::GlyphEntry]>,
        std::sync::Arc<[bool]>,
    ) {
        let constraint_glyphs: std::sync::Arc<
            [crate::scene::parametric_constraints::GlyphEntry],
        > = if is_paper {
            std::sync::Arc::from([])
        } else {
            let scope = tab.current_parametric_scope();
            tab.scene.cached_glyph_placements(
                scope,
                vp_size,
                self.prefs.show_constraint_values,
                self.prefs.constraint_bar_display,
                self.prefs.constraint_bar_mode,
            )
        };
        // Selection stays OUTSIDE the cache (applied post-hoc): a selection
        // change must not invalidate the placement memo.
        let constraint_glyph_selected: std::sync::Arc<[bool]> = constraint_glyphs
            .iter()
            .map(|entry| tab.scene.session.selection_set.selected_constraint == Some(entry.id))
            .collect();
        (constraint_glyphs, constraint_glyph_selected)
    }

    /// The gaps that kept HATCH from a closed boundary, with the marker
    /// of Geometry Cleanup. That one marks nothing while a command runs.
    fn hatch_gap_markers(
        &self,
        i: usize,
        tab: &DocumentTab,
        vp_size: (f32, f32),
        vp_bounds: iced::Rectangle,
    ) -> Vec<crate::ui::overlay::CleanupMarker> {
        let gap_marks = self.hatch_gap_marks(i);
        if gap_marks.is_empty() {
            Vec::new()
        } else {
            let pane = PaneProjection::active(tab, vp_size, vp_bounds);
            gap_marks
                .into_iter()
                .map(|(at, active)| (pane.point(at), active))
                .filter(|(pos, _)| pane.bounds.contains(*pos))
                .map(|(pos, active)| crate::ui::overlay::CleanupMarker { pos, active })
                .collect()
        }
    }

    /// Pane move (drag-to-swap) visuals: source pane rect + the drop
    /// target pane under the cursor.
    fn pane_move_rects(
        &self,
        tab: &DocumentTab,
        is_paper: bool,
    ) -> (Option<iced::Rectangle>, Option<iced::Rectangle>) {
        match self.layout_ui.pane_move_from {
            Some(from) if !is_paper => {
                let sel_ref = tab.scene.selection.borrow();
                let (vw, vh) = sel_ref.view.vp_size;
                let cursor = sel_ref.input.last_move_pos;
                let tiles = tab.scene.view_state.model_tiles.borrow();
                let px = |t: &crate::scene::ModelTile| iced::Rectangle {
                    x: t.rect.x * vw,
                    y: t.rect.y * vh,
                    width: t.rect.width * vw,
                    height: t.rect.height * vh,
                };
                let src = tiles.get(from).map(px);
                let drop = cursor.and_then(|c| {
                    tiles.iter().enumerate().find(|(i, t)| {
                        *i != from
                            && c.x >= t.rect.x * vw
                            && c.x < (t.rect.x + t.rect.width) * vw
                            && c.y >= t.rect.y * vh
                            && c.y < (t.rect.y + t.rect.height) * vh
                    })
                });
                (src, drop.map(|(_, t)| px(t)))
            }
            _ => (None, None),
        }
    }

    /// The crosshair's look for what the pointer is doing.
    fn crosshair_options(
        &self,
        tab: &DocumentTab,
        is_paper: bool,
        vp_size: (f32, f32),
        vp_bounds: iced::Rectangle,
    ) -> crate::ui::overlay::CrosshairOptions {
        // Keep the hollow pickbox at rest. Use the standard LINE/RECTANG
        // dot crosshair only after the first window/crossing corner.
        // No OSNAP or selection behavior changes.
        let selecting_window = tab.active_cmd.is_none()
            && tab.scene.selection.borrow().gesture.box_anchor.is_some();
        let point_cursor = selecting_window
            || tab
                .active_cmd
                .as_ref()
                .is_some_and(|cmd| !cmd.needs_entity_pick() && !cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        crate::ui::overlay::CrosshairOptions {
            viewport: tab.scene.session.active_viewport
                .and_then(|handle| tab.scene.viewport_screen_region(handle, vp_size)),
            size_percent: self.prefs.cursor_size,
            pick_box: self.prefs.pick_box,
            cursor_type: self.prefs.cursor_type,
            point_mode: point_cursor,
            color: self.prefs.crosshair_color,
            isometric: self.prefs.isometric_drafting,
            iso_plane: self.prefs.iso_plane,
            snap_angle_deg: self.prefs.snap_angle_deg,
            ucs_angles: ucs_crosshair_angles(tab, is_paper, vp_size, vp_bounds),
            pick_pending: self.pending_pick_label().is_some(),
            matchprop_source_pick: tab
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.name() == "MATCHPROP" && c.needs_entity_pick()),
            matchprop_pickbox: tab
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.name() == "MATCHPROP"),
            // A command asking for objects shows the pickbox alone, so
            // picking reads apart from both idle and point input (#1661).
            hide_arms: tab
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.needs_entity_pick() || c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())),
            // An infinite-line preview runs along the arms; keep them
            // short so the preview stays visible past them (#1437)
            // without hiding the cursor itself.
            short_arms: tab
                .active_cmd
                .as_ref()
                .is_some_and(|c| matches!(c.name(), "XLINE" | "RAY")),
            snap_color: self.prefs.snap_marker_color,
            snap_size: self.theme.model_space.snap_marker_size as f32,
            magnet: self.prefs.autosnap_magnet,
            aperture: self.snapper.osnap_radius_px,
        }
    }

    /// The colours and sizes of selection boxes and grips.
    fn selection_visuals(&self) -> crate::ui::overlay::SelectionVisualOptions {
        crate::ui::overlay::SelectionVisualOptions {
            area: self.theme.model_space.selection_area,
            opacity: self.theme.model_space.selection_opacity,
            window_color: self.theme.model_space.selection_window_color,
            crossing_color: self.theme.model_space.selection_crossing_color,
            highlight_color: self.theme.model_space.selection_highlight_color,
            grip_size: self.theme.model_space.grip_size as f32,
            grip_color: self.theme.model_space.grip_color,
            grip_hot: self.theme.model_space.grip_hot,
            grip_hover: self.theme.model_space.grip_hover,
            grip_dynamic: self.prefs.block_editor.dynamic_grip_color,
            grip_rgb: self.theme.model_space.grip_rgb,
            grip_hot_rgb: self.theme.model_space.grip_hot_rgb,
            grip_hover_rgb: self.theme.model_space.grip_hover_rgb,
        }
    }

    /// The parameters and actions of the edited block, drawn as dimensions.
    fn authoring_dimensions(
        &self,
        tab: &DocumentTab,
        vp_bounds: iced::Rectangle,
    ) -> Vec<crate::ui::overlay::AuthoringDimension> {
        let Some(session) = tab.active_block_edit_session() else {
            return Vec::new();
        };
        let action_handles: std::collections::HashSet<_> =
            crate::scene::block_actions::actions(
                &tab.scene.session.document,
                session.br_handle,
            )
            .into_iter()
            .map(|(handle, _, _, _)| handle)
            .collect();
        self.authoring_graphics(tab, session)
            .into_iter()
            .filter_map(|(handle, graphic, marker_tail)| {
                authoring_dimension(
                    (tab, session),
                    vp_bounds,
                    handle,
                    action_handles.contains(&handle),
                    graphic,
                    marker_tail,
                )
            })
            .collect()
    }

    /// The graphic of each parameter and action of the edited block, with
    /// the point its markers point away from.
    fn authoring_graphics(
        &self,
        tab: &DocumentTab,
        session: &BlockEditSession,
    ) -> Vec<(
        Handle,
        crate::scene::block_distance_parameter::Graphic,
        document::types::Vector3,
    )> {
        crate::scene::block_distance_parameter::parameters(
            &tab.scene.session.document,
            session.br_handle,
        )
        .iter()
            .map(|p| {
            (
                    p.handle,
                crate::scene::block_distance_parameter::graphic(p),
                p.native.definition_base_point,
            )
        })
        .chain(crate::scene::block_point_parameter::parameters(&tab.scene.session.document, session.br_handle).into_iter().map(|(handle, p)| {
            (handle, crate::scene::block_distance_parameter::Graphic::default(), p.parameter.definition_point)
        }))
        .chain(
            crate::scene::block_orientation_parameter::parameters(
                &tab.scene.session.document,
                session.br_handle,
            )
            .iter()
            .map(|p| {
                (
                    p.handle,
                    crate::scene::block_orientation_parameter::graphic(p),
                    crate::scene::block_orientation_parameter::marker_tail(p),
                )
            }),
        )
        .chain(
            crate::scene::block_basepoint::parameter(
                &tab.scene.session.document,
                session.br_handle,
            )
            .map(|(handle, p)| (handle, p.parameter.definition_point))
            .or_else(|| {
                let name = tab
                    .scene
                    .session.document
                    .block_records
                    .iter()
                    .find(|record| record.handle == session.br_handle)?
                    .name
                    .as_str();
                Some((
                    session.br_handle,
                    crate::scene::render_graph::block_base_point(
                        &tab.scene.session.document,
                        name,
                    ),
                ))
            })
            .map(|(handle, point)| {
                (
                    handle,
                    crate::scene::block_basepoint::marker_graphic(
                        &tab.scene.session.document,
                        session.br_handle,
                        point,
                    ),
                    point,
                )
            }),
        )
        .chain(
            crate::scene::block_lookup::parameters(
                &tab.scene.session.document,
                session.br_handle,
            )
            .into_iter()
            .map(|(handle, p)| {
                let mut g = crate::scene::block_distance_parameter::Graphic::default();
                g.lookup_grips.push(p.parameter.definition_point);
                g.labels
                    .push((p.parameter.definition_point, p.lookup_name.clone()));
                (handle, g, p.parameter.definition_point)
            }),
        )
        .chain(crate::scene::block_authoring::edit::items(&tab.scene.session.document, session.br_handle).into_iter().filter_map(|item| {
            let native = tab.scene.session.document.objects.get(&item.handle)?;
            if matches!(native, document::objects::ObjectType::DynamicBlock(object) if matches!(object.data, document::objects::DynamicBlockData::PropertiesTable(_))) {
                Some((item.handle, item.graphic, item.grips.first()?.1))
            } else { None }
        }))
        .chain(
            crate::scene::block_actions::actions(
                &tab.scene.session.document,
                session.br_handle,
            )
            .into_iter()
            .map(|(handle, action, _, _)| {
                let mut g = crate::scene::block_distance_parameter::Graphic::default();
                let frame = crate::scene::block_actions::frame_outline(
                    &tab.scene.session.document,
                    handle,
                );
                g.lines.extend(
                    frame
                        .iter()
                        .zip(frame.iter().cycle().skip(1))
                        .take(frame.len())
                        .map(|(a, b)| [*a, *b]),
                );
                if !self.prefs.block_editor.action_bars {
                    g.grips.push((action.display_location, false));
                    g.labels.push((action.display_location, action.element.name.clone()));
                } else if tab.selected_authoring!=Some(handle) {
                    g.lines.clear();
                }
                (handle, g, action.display_location)
            }),
        )
        .collect()
    }
}

/// The symbol beside the cursor over a constrained object.
fn constraint_cursor_badge(tab: &DocumentTab, is_paper: bool) -> Option<String> {
    if is_paper {
        None
    } else {
        tab.scene.highlights.hover_highlight.and_then(|handle| {
            tab.scene
                .parametric_constraint_set(tab.current_parametric_scope())
                .and_then(|set| {
                    set.constraints_touching(handle)
                        .find(|constraint| {
                            constraint.kind
                                == crate::scene::parametric_constraints::ConstraintKind::Concentric
                        })
                        .or_else(|| set.constraints_touching(handle).next())
                })
                .map(|constraint| constraint.kind.glyph_symbol().to_string())
        })
    }
}

/// A dragged grip stays where the drag started, and so does a
/// frame through it; a rubber band runs from it to the cursor.
fn selected_screen_grips(view: &GripView) -> (Vec<ScreenGrip>, Option<(Point, Point)>) {
    let tab = view.tab;
    let mut rubber = None;
    let screen_grips = match tab.active_grip.as_ref() {
        Some(edit) => {
            // Every grip stays where it was when the drag
            // started; the dragged one marks its start point.
            // Borrow the grip list instead of deep-cloning
            // it (up to MAX_SELECTED_GRIPS GripDefs) per frame.
            let list: &[crate::scene::model::object::GripDef] =
                match &tab.drag_start_grips {
                    Some(((handle, id, start), grips, owners))
                        if (*handle, *id, *start)
                            == (edit.handle, edit.grip_id, edit.origin_world)
                            && grips.len() == tab.selected_grips.len()
                            && owners == &tab.selected_grip_handles =>
                    {
                        grips.as_slice()
                    }
                    _ => &tab.selected_grips,
                };
            // A circle's quadrant stretches from its centre.
            let base = match tab.scene.session.document.get_entity(edit.handle) {
                Some(document::EntityType::Circle(circle)) => {
                    let centre = circle.center_wcs();
                    glam::DVec3::new(centre.x, centre.y, centre.z)
                }
                _ => edit.origin_world,
            };
            let ends = view.project(&[
                crate::entities::common::square_grip(0, base),
                crate::entities::common::square_grip(1, edit.last_world),
            ]);
            if let [(_, from, ..), (_, to, ..)] = ends.as_slice() {
                rubber = Some((*from, *to));
            }
            view.project(list)
        }
        None => view.project(&tab.selected_grips),
    };
    (screen_grips, rubber)
}

/// A single selected MTEXT shows its actual text-box frame,
/// with the same insertion, width and rotation as its grips.
fn mtext_frame(view: &GripView) -> Option<Vec<Point>> {
    let tab = view.tab;
    let handle = tab
        .selected_grip_handles
        .first()
        .copied()
        .filter(|h| tab.selected_grip_handles.iter().all(|owner| owner == h))?;
    let Some(document::EntityType::MText(mt)) = tab.scene.session.document.get_entity(handle) else {
        return None;
    };
    // Layout is independent of the camera. Reuse it while the
    // document revision and selected entity stay unchanged.
    let key = (tab.scene.epochs.geometry_epoch, handle);
    let (b, columns) = match tab.mtext_frame.get() {
        Some((revision, h, bounds)) if (revision, h) == key => bounds,
        _ => {
            let layout = crate::entities::mtext::layout_of(mt, &tab.scene.session.document, false);
            let bounds = (layout.local_bounds, layout.columns);
            tab.mtext_frame.set(Some((key.0, key.1, bounds)));
            bounds
        }
    };
    let h = mt.height.abs().max(1e-9);
    let width = crate::entities::mtext::box_width(mt, columns);
    use document::entities::AttachmentPoint as A;
    let anchor = match mt.attachment_point {
        A::TopCenter | A::MiddleCenter | A::BottomCenter => 0.5,
        A::TopRight | A::MiddleRight | A::BottomRight => 1.0,
        _ => 0.0,
    };
    let width = width.max(if b[0] <= b[2] { f64::from(b[2] - b[0]) } else { h });
    let left = -anchor * width;
    let (mut bottom, mut top) = if b[1] <= b[3] {
        (f64::from(b[1]).min(0.0), f64::from(b[3]).max(0.0))
    } else { (-h, 0.0) };
    if let Some(height) = mt.rectangle_height.filter(|height| *height > 0.0) {
        let vertical = match mt.attachment_point {
            A::MiddleLeft | A::MiddleCenter | A::MiddleRight => 0.5,
            A::BottomLeft | A::BottomCenter | A::BottomRight => 1.0,
            _ => 0.0,
        };
        bottom = bottom.min(-(1.0 - vertical) * height);
        top = top.max(vertical * height);
    }
    let [along, up] = crate::entities::mtext_plane::reading_axes(mt);
    let base = glam::DVec3::new(mt.insertion_point.x, mt.insertion_point.y, mt.insertion_point.z);
    let corners: Vec<_> = [(left, top), (left + width, top), (left + width, bottom), (left, bottom)]
        .into_iter().map(|(x,y)| crate::entities::common::square_grip(0,
            base + along * x + up * y)).collect();
    let projected: Vec<_> = view.project(&corners).into_iter().map(|g| g.1).collect();
    (projected.len() == 4).then_some(projected)
}

/// Zoomed out, a short segment's midpoint grip would cover
/// its end grips: it is left out, as the pick leaves it.
/// With no segment-mid grips at all the grid pass is
/// provably all-false, so skip building it (and the
/// collected pairs) entirely.
fn crowded_midpoints(screen_grips: &[ScreenGrip]) -> Vec<bool> {
    if screen_grips
        .iter()
        .any(|(_, _, mid, shape, _)| {
            crate::scene::pick::grip::is_segment_mid(*shape, *mid)
        }) {
        crate::scene::pick::grip::crowded_segment_mids(
            &screen_grips
                .iter()
                .map(|(_, screen, mid, shape, _)| {
                    (
                        (screen.x.is_finite() && screen.y.is_finite())
                            .then_some(*screen),
                        crate::scene::pick::grip::is_segment_mid(*shape, *mid),
                    )
                })
                .collect::<Vec<_>>(),
        )
    } else {
        Vec::new()
    }
}

/// The frame of every selected CV spline and spline-fit 2D or 3D
/// polyline: its frame-vertex grips joined in order.
fn control_polygons(tab: &DocumentTab, owned_grips: &[OwnedGrip]) -> Vec<(Vec<Point>, bool, bool)> {
    let mut framed: Vec<document::Handle> = Vec::new();
    let mut framed_seen: rustc_hash::FxHashSet<document::Handle> =
        rustc_hash::FxHashSet::default();
    for (owner, _, _) in owned_grips {
        if framed_seen.insert(*owner) {
            framed.push(*owner);
        }
    }
    // With many framed owners, group grip points by (owner, shape)
    // in one pass instead of rescanning every grip per owner below
    // (the single-spline case keeps the direct scan).
    let mut points_by_owner: rustc_hash::FxHashMap<
        document::Handle,
        (Vec<iced::Point>, Vec<iced::Point>),
    > = rustc_hash::FxHashMap::default();
    if framed.len() > 2 {
        for (owner, pos, shape) in owned_grips {
            let entry = points_by_owner.entry(*owner).or_default();
            match shape {
                crate::scene::model::object::GripShape::Circle => entry.0.push(*pos),
                crate::scene::model::object::GripShape::Square => entry.1.push(*pos),
                _ => {}
            }
        }
    }
    framed
        .into_iter()
        .filter_map(|handle| {
            let (closed, dotted, grip_shape) = match tab.scene.session.document.get_entity(handle) {
                Some(document::EntityType::Spline(spline))
                    if crate::entities::spline::shows_control_vertices(spline) =>
                {
                    (
                        spline.flags.closed || spline.flags.periodic,
                        false,
                        crate::scene::model::object::GripShape::Circle,
                    )
                }
                Some(document::EntityType::Polyline2D(polyline))
                    if polyline.flags.bits() & 4 != 0 =>
                {
                    (
                        polyline.is_closed(),
                        true,
                        crate::scene::model::object::GripShape::Square,
                    )
                }
                Some(document::EntityType::Polyline3D(polyline))
                    if polyline.smooth_type
                        != document::entities::polyline3d::SmoothSurfaceType::None =>
                {
                    (
                        polyline.is_closed(),
                        true,
                        crate::scene::model::object::GripShape::Square,
                    )
                }
                _ => return None,
            };
            let points: Vec<_> =
                if let Some((circles, squares)) = points_by_owner.get_mut(&handle) {
                    match grip_shape {
                        crate::scene::model::object::GripShape::Circle => {
                            std::mem::take(circles)
                        }
                        _ => std::mem::take(squares),
                    }
                } else {
                    owned_grips
                        .iter()
                        .filter(|(owner, _, shape)| {
                            *owner == handle && *shape == grip_shape
                        })
                        .map(|(_, pos, _)| *pos)
                        .collect()
                };
            (points.len() >= 2).then_some((points, closed, dotted))
        })
        .collect()
}

/// The UCS axes' directions on screen, for a crosshair that follows them.
fn ucs_crosshair_angles(
    tab: &DocumentTab,
    is_paper: bool,
    vp_size: (f32, f32),
    vp_bounds: iced::Rectangle,
) -> Option<([f64; 2], bool)> {
    let (_, ux, uy, uz) = tab.ucs_xform().axes();
    let axes = (ux.as_vec3(), uy.as_vec3(), uz.as_vec3());
    if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame(vp_size) {
        crate::ui::overlay::ucs_crosshair_angles(vp_cam.view_proj_rte(full), full, axes)
    } else if !is_paper {
        let cam = tab.scene.view_state.camera.borrow();
        crate::ui::overlay::ucs_crosshair_angles(cam.view_proj_rte(vp_bounds), vp_bounds, axes)
    } else {
        None
    }
}

/// The edited block's visibility parameter: its place, name and rect, and
/// whether it is picked.
fn authoring_visibility(
    tab: &DocumentTab,
    vp_bounds: iced::Rectangle,
) -> Option<(Point, String, iced::Rectangle, bool)> {
    tab.active_block_edit_session().and_then(|session| {
        let parameter = crate::scene::block_visibility::parameter(
            &tab.scene.session.document,
            session.br_handle,
        )?;
        let native_point = crate::scene::block_grips::config::locations(
            &tab.scene.session.document,
            session.br_handle,
            parameter.handle,
        )
        .ok()
        .and_then(|grips| grips.into_iter().next())
        .map(|grip| grip.point)
        .unwrap_or(parameter.def_point);
        let location = glam::DVec3::new(native_point.x, native_point.y, native_point.z);
        let point = tab.scene.view_state.camera.borrow().project(location, vp_bounds)?;
        let point = iced::Point::new(vp_bounds.x + point.x, vp_bounds.y + point.y);
        (point.x.is_finite() && point.y.is_finite()).then(|| {
            (
                point,
                parameter.name.clone(),
                vp_bounds,
                tab.selected_authoring == Some(parameter.handle),
            )
        })
    })
}

/// The edited block's point parameters: their place, label place, name and
/// rect, and whether each is picked.
fn authoring_points(
    tab: &DocumentTab,
    vp_bounds: iced::Rectangle,
) -> Vec<(Point, Point, String, iced::Rectangle, bool)> {
    tab.active_block_edit_session()
        .map(|session| {
            crate::scene::block_point_parameter::parameters(
                &tab.scene.session.document,
                session.br_handle,
            )
            .into_iter()
            .filter_map(|(handle, parameter)| {
                let project = |point: document::types::Vector3| {
                    let point = tab.scene.view_state.camera.borrow().project(
                        glam::DVec3::new(point.x, point.y, point.z),
                        vp_bounds,
                    )?;
                    (point.x.is_finite() && point.y.is_finite()).then_some(
                        iced::Point::new(vp_bounds.x + point.x, vp_bounds.y + point.y),
                    )
                };
                Some((
                    project(parameter.parameter.definition_point)?,
                    project(parameter.definition_label_point)?,
                    parameter.position_name.clone(),
                    vp_bounds,
                    tab.selected_authoring == Some(handle)
                        || tab.active_cmd.as_ref().is_some_and(|command| {
                            command.selection_markers().is_some_and(|c| c.selection_marker_selected(handle))
                        }),
                ))
            })
            .collect()
        })
        .unwrap_or_default()
}

/// One parameter or action projected onto the viewport.
fn authoring_dimension(
    (tab, session): (&DocumentTab, &BlockEditSession),
    vp_bounds: iced::Rectangle,
    handle: Handle,
    is_action: bool,
    mut graphic: crate::scene::block_distance_parameter::Graphic,
    marker_tail: document::types::Vector3,
) -> Option<crate::ui::overlay::AuthoringDimension> {
    let native_grips = crate::scene::block_grips::config::apply_graphic(&tab.scene.session.document, session.br_handle, handle, &mut graphic);
    let project = |p: document::types::Vector3| {
        let p = tab
            .scene
            .view_state.camera
            .borrow()
            .project(glam::DVec3::new(p.x, p.y, p.z), vp_bounds)?;
        (p.x.is_finite() && p.y.is_finite())
            .then_some(iced::Point::new(vp_bounds.x + p.x, vp_bounds.y + p.y))
    };
    let lines = graphic
        .lines
        .into_iter()
        .map(|[a, b]| Some([project(a)?, project(b)?]))
        .collect::<Option<Vec<_>>>()?;
    let labels = graphic
        .labels
        .into_iter()
        .map(|(point, label)| Some((project(point)?, label)))
        .collect::<Option<Vec<_>>>()?;
    let grips = graphic
        .grips
        .into_iter()
        .map(|(point, oriented)| {
            Some((
                project(point)?,
                if oriented {
                    let tail = native_grips.as_ref().and_then(|grips| grips.iter().find(|grip| grip.point == point))
                        .and_then(|grip| grip.direction.map(|direction| point - direction)).unwrap_or(marker_tail);
                    Some(project(tail)?)
                } else {
                    None
                },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(crate::ui::overlay::AuthoringDimension {
        selected: tab.selected_authoring == Some(handle)
            || tab.active_cmd.as_ref().is_some_and(|command| command.selection_markers().is_some_and(|c| c.selection_marker_selected(handle))),
        is_action,
        lines,
        base_grips: graphic
            .base_grips
            .into_iter()
            .map(project)
            .collect::<Option<Vec<_>>>()?,
        lookup_grips: graphic
            .lookup_grips
            .into_iter()
            .map(project)
            .collect::<Option<Vec<_>>>()?,
        round_grips: graphic
            .round_grips
            .into_iter()
            .map(project)
            .collect::<Option<Vec<_>>>()?,
        dimensions: graphic
            .dimensions
            .into_iter()
            .map(|[a, b]| Some([project(a)?, project(b)?]))
            .collect::<Option<Vec<_>>>()?,
        labels,
        grips,
        clip: vp_bounds,
    })
}
