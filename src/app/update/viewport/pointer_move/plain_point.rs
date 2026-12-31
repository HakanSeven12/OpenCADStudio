//! The light pass for a plain point pick while the cursor is still moving.

use super::*;

impl OpenCADStudio {

    /// Moves the crosshair and the rubber band at once; snaps are sampled at a
    /// limited rate, and the full snap pass waits until the cursor rests.
    pub(super) fn move_plain_point(
        &mut self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
    ) -> Task<Message> {
        let PanePointer { p, p_full, tile_b, vp_size } = at;
        let throttle_started = crate::perf::enabled().then(Instant::now);
        let (vw, vh) = vp_size;
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vw,
            height: vh,
        };
        let cursor_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let (view_rot, eye) = match edit_cam {
            Some(cam) => (cam.view_proj_rte(bounds), cam.eye()),
            None => {
                let camera = self.tabs[i].scene.view_state.camera.borrow();
                (camera.view_proj_rte(bounds), camera.eye())
            }
        };
        let view = PaneView { bounds, view_rot, eye };
        // On large drawings, finding snap candidates can cost more
        // than updating the cursor. Keep the crosshair and
        // rubber-band current for every event, but cap this expensive
        // preview pass at 60 Hz or less when queries are slow. Click and settled-dwell paths still run
        // the authoritative full snap at the exact pointer position.
        self.sync_tangent_snaps(i);
        let live_preview_enabled = self.snapper.has_live_preview_enabled();
        let run_live_preview = live_preview_enabled
            && self
                .snap_ui.snap_dwell
                .as_ref()
                .is_some_and(|dwell| dwell.discrete_preview_due_at(Instant::now()));
        let sample_started = run_live_preview.then(Instant::now);
        // A command that hides its resident sources must keep
        // its edited geometry updating during the lightweight mouse path,
        // unlike a point-only rubber band. Cap it to the same 60 Hz
        // preview budget rather than running full snapping each event.
        let refresh_replacement_preview = self.tabs[i].active_cmd.as_ref().is_some_and(|cmd| {
            !cmd.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).is_empty() || cmd.block_parameter_test().and_then(|c| c.block_parameter_target()).is_some()
        }) && (run_live_preview
            || self
                .snap_ui.snap_dwell
                .as_ref()
                .is_some_and(|dwell| dwell.discrete_preview_due_at(Instant::now())));
        // With no supported snap modes enabled, this live
        // pass cannot produce a snap. Avoid even querying the large scene
        // index; the full settled/click pass remains authoritative.
        let snap = if run_live_preview {
            self.sample_plain_point_snap(i, at, view, edit_cam, cursor_world)
        } else if live_preview_enabled {
            self.kept_sample_snap(i, at, bounds)
        } else {
            // Only modes of the settled pass are on (PER alone, say): its
            // marker stays while it is in the aperture (#5498).
            let previous = self.tabs[i].snap_result.map(|mut hit| {
                hit.screen.x -= tile_b.x;
                hit.screen.y -= tile_b.y;
                hit
            });
            crate::snap::keep_settled_only(None, previous, p, self.snapper.osnap_radius_px, |_| false)
        };
        // Keep the pale, stationary STRETCH reference snappable in the
        // capped fast path, without restoring its hidden resident wires or
        // feeding its geometry into the main drawing interaction index.
        let original_snap = if run_live_preview || refresh_replacement_preview {
            self.command_original_snap_hit(i, p, view_rot, eye, bounds)
        } else {
            None
        };
        let snap = crate::snap::merge_snap(snap, original_snap, p);
        // An unsampled move far off the dwelt point still ends that dwell.
        if let (false, true, Some(dwelt)) = (
            run_live_preview,
            self.snapper.tracking_active(),
            self.snapper.last_snap_world,
        ) {
            let wires =
                self.tabs[i].scene.pick_wires_near(dwelt, 1.0, view_rot, eye, bounds);
            self.snapper.note_unsampled_move(
                p,
                &wires,
                view_rot,
                eye,
                bounds,
                Instant::now(),
            );
        }
        let world = self.plain_point_world(i, p, view, cursor_world, snap);
        self.tabs[i].last_cursor_world = world;
        self.tabs[i].last_cursor_screen = p_full;
        let mut snap = snap;
        if let Some(hit) = snap.as_mut() {
            hit.screen.x += tile_b.x;
            hit.screen.y += tile_b.y;
        }
        self.tabs[i].snap_result = snap;
        let refresh_preview = refresh_replacement_preview
            || self.tabs[i].active_cmd.as_ref().is_some_and(|cmd| {
                matches!(cmd.name(), "FROM" | "MTP" | "POINTFILTER" | "TRACKING")
            });
        if refresh_preview {
            // Rebuild only the command overlay, not the resident drawing;
            // the full snap pass still waits for the normal dwell tick.
            self.refresh_active_cmd_preview(i);
        }
        // The fast indexed preview above now updates OTRACK's acquisition
        // clock from real, current geometry. Do NOT erase that clock here:
        // resetting dwell_since on every pointer movement made acquisition
        // impossible until the user stopped and triggered extra ticks.
        // A sampled absence / change is handled by update_otrack_dwell;
        // unsampled frames keep the last verified observation untouched.
        // Re-arm the dwell — tick fires SNAP_DWELL_MS after the last move.
        if let Some(dwell) = self.snap_ui.snap_dwell.as_mut() {
            dwell.last_move_at = Instant::now();
            dwell.point = p_full;
            dwell.tab = i;
            dwell.preview_dirty = !refresh_preview;
            dwell.snap_resolved = false;
            if run_live_preview || refresh_replacement_preview {
                dwell.last_preview_snap_at = Instant::now();
                if let Some(started) = sample_started {
                    dwell.preview_snap_interval = crate::app::SnapDwell::sample_interval(started.elapsed());
                }
            }
        }
        let throttle_ms = crate::perf::elapsed_ms(throttle_started);
        if throttle_ms >= 1.0 {
            crate::perf_record!(
                "[perf] pointer-move mode=command phase=discrete-snap {throttle_ms:.2}ms"
            );
        }
        Task::none()
    }

    /// The marker of the last sample, kept until the next sample decides.
    fn kept_sample_snap(
        &self,
        i: usize,
        at: PanePointer,
        bounds: iced::Rectangle,
    ) -> Option<crate::snap::SnapResult> {
        let PanePointer { p_full, tile_b, .. } = at;
        // Keep the last sample's marker until the next sample decides.
        // The object under the cursor offers its nearest point from
        // anywhere along it (#1914), so that marker is often outside
        // the aperture; dropping it here made the point jump between
        // the snap and the cursor on every other move (#2882).
        self.tabs[i]
            .snap_result
            .filter(|hit| {
                hit.snap_type != crate::snap::SnapType::Intersection
                    || (self.snapper.has_live_intersection_enabled()
                        && tile_b.contains(hit.screen)
                        && crate::snap::pulling_snap(
                            Some(*hit),
                            p_full,
                            self.snapper.osnap_radius_px,
                        )
                        .is_some())
            })
            .map(|mut hit| {
                // This cached hit is in canvas pixels. The new hit is
                // published with the pane offset after local evaluation.
                hit.screen.x -= tile_b.x;
                hit.screen.y -= tile_b.y;
                hit
            })
            .filter(|hit| self.snapper.snap_visible_in_viewport(hit.screen, bounds))
    }

    /// The point a moving cursor gives: the snap that pulls it, or the cursor
    /// held to the drafting constraint and elevation.
    fn plain_point_world(
        &mut self,
        i: usize,
        p: Point,
        view: PaneView,
        cursor_world: glam::DVec3,
        snap: Option<crate::snap::SnapResult>,
    ) -> glam::DVec3 {
        let PaneView { bounds, view_rot, eye } = view;
        match crate::snap::pulling_snap(snap, p, self.snapper.osnap_radius_px) {
            Some(hit) => hit.world,
            None => {
                let mut pt = cursor_world;
                let uses_command_cursor_plane = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_plane()))
                    .is_some();
                let drafting_base = if uses_command_cursor_plane {
                    self.command_drafting_base(i)
                } else {
                    self.point_input.last_point
                };
                if let Some(base) = drafting_base.filter(|_| uses_command_cursor_plane) {
                    if let Some((point, _)) =
                        self.drafting_point(i, p, pt, base, PaneView { bounds, view_rot, eye })
                    {
                        pt = point;
                    }
                }
                if !uses_command_cursor_plane {
                    let mut drafted_elevation = false;
                    if let Some(base) = drafting_base {
                        // Match the authoritative Ortho/Polar path, including
                        // elevated drafting planes and the UCS Z direction.
                        if let Some((point, on_z)) =
                            self.drafting_point(i, p, pt, base, PaneView { bounds, view_rot, eye })
                        {
                            pt = point;
                            drafted_elevation = true;
                            let up = (point - base).dot(self.tabs[i].ucs_xform().axes().3);
                            if on_z && up != 0.0 {
                                self.otrack.otrack_active = Some((base, (point - base).normalize()));
                                self.otrack.otrack_cross = None;
                                self.otrack.otrack_kind = Some(if up > 0.0 {
                                    crate::snap::TrackingKind::PlusZ
                                } else {
                                    crate::snap::TrackingKind::MinusZ
                                });
                            }
                        }
                    }
                    if self.tabs[i].active_ucs.is_none() && !drafted_elevation {
                        pt.z = self.drafting_elevation(i);
                    }
                }
                pt
            }
        }
    }

    /// One sample of the snaps that follow a moving cursor, in pane pixels.
    fn sample_plain_point_snap(
        &mut self,
        i: usize,
        at: PanePointer,
        view: PaneView,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        cursor_world: glam::DVec3,
    ) -> Option<crate::snap::SnapResult> {
        let PanePointer { p, tile_b, .. } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let all_wires = self.pane_wires(i, edit_cam, bounds);
        let intersections = self.snapper.has_live_intersection_enabled();
        let nearest = self.snapper.snap_enabled
            && self.snapper.is_on(crate::snap::SnapType::Nearest);
        let deferred = self.snapper.offers_deferred();
        let nearest_wires = (nearest || deferred).then(|| all_wires.clone());
        let candidate_started = crate::perf::enabled().then(Instant::now);
        let (snap_candidates, intersections_ready) = self.tabs[i]
            .scene
            .interaction_snap_preview_candidates_near(
            all_wires,
            cursor_world,
            crate::scene::PickView { view_rot, eye, bounds },
            self.snapper.osnap_radius_px,
            intersections,
        );
        let candidate_ms = crate::perf::elapsed_ms(candidate_started);
        let evaluation_started = crate::perf::enabled().then(Instant::now);
        let snap = self.snapper.snap_discrete_preview_stable(
            p,
            &snap_candidates,
            view_rot,
            eye,
            bounds,
            self.tabs[i].snap_result,
        );
        let snap = if intersections_ready {
            let intersection = self.snapper.snap_intersection_preview(
                crate::snap::SnapView { cursor_world, cursor_screen: p, view_rot, eye, bounds },
                &snap_candidates,
                self.tabs[i].snap_result,
            );
            crate::snap::merge_stable_preview(
                snap,
                intersection,
                p,
                self.tabs[i].snap_result,
            )
        } else {
            snap
        };
        // Nearest and a deferred TAN/PER use a query of their own when
        // Intersection deferred and the preview candidates omit segments.
        let near_candidates = nearest_wires
            .filter(|_| !intersections_ready)
            .map(|wires| {
                self.tabs[i].scene.interaction_snap_hover_candidates_near(
                    wires,
                    cursor_world,
                    crate::scene::PickView { view_rot, eye, bounds },
                    self.snapper.osnap_radius_px,
                    true,
                )
            });
        let near_candidates = near_candidates.as_ref().unwrap_or(&snap_candidates);
        let snap = if nearest {
            let near = self.snapper.snap_nearest_preview(
                cursor_world,
                p,
                near_candidates,
                view_rot,
                eye,
                bounds,
            );
            crate::snap::merge_snap(snap, near, p)
        } else {
            snap
        };
        let deferred = self.snapper.snap_deferred_preview(
            cursor_world,
            p,
            near_candidates,
            view_rot,
            eye,
            bounds,
        );
        self.snapper.update_centre_cue(
            cursor_world,
            p,
            &snap_candidates,
            view_rot,
            eye,
            bounds,
        );
        // Feed live point candidates into the OTRACK acquisition
        // timer even while the expensive full snap pass is deferred.
        // Previously the 250ms clock often started only after the
        // stationary dwell tick, so a truly still cursor could not
        // acquire a point without extra mouse movements.
        if self.snapper.tracking_active() {
            self.snapper.update_otrack_dwell(
                snap,
                &snap_candidates,
                view_rot,
                eye,
                bounds,
                Instant::now(),
            );
        }
        if crate::perf::enabled() {
            Self::record_snap_preview(&snap_candidates, candidate_ms, evaluation_started);
        }
        // An Apparent Intersection, PER or TAN marker, and the hovered
        // object's offer (#1914), come only from the settled pass: keep
        // them while they still hold instead of blinking off on every
        // moved pixel. The cached hit is in canvas pixels; this pass
        // works in pane pixels.
        let previous = self.tabs[i].snap_result.map(|mut hit| {
            hit.screen.x -= tile_b.x;
            hit.screen.y -= tile_b.y;
            hit
        });
        let radius = self.snapper.osnap_radius_px;
        let reach = self.snapper.hover_reach_px();
        let kept = crate::snap::keep_settled_only(snap, previous, p, radius, |hit| {
            crate::snap::hovers_source(
                hit,
                &snap_candidates,
                cursor_world,
                p,
                view_rot,
                eye,
                bounds,
                reach,
            )
        });
        crate::snap::merge_deferred(kept, deferred, p)
    }

    /// Records a slow snap sample.
    fn record_snap_preview(
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        candidate_ms: f64,
        evaluation_started: Option<Instant>,
    ) {
        let evaluation_ms = crate::perf::elapsed_ms(evaluation_started);
        let feature_count = snap_candidates
            .snap_points()
            .map_or(0, |items| items.len())
            .saturating_add(
                snap_candidates
                    .key_vertices()
                    .map_or(0, |items| items.len()),
            )
            .saturating_add(
                snap_candidates
                    .key_segments()
                    .map_or(0, |items| items.len()),
            );
        let snap_preview_ms = candidate_ms + evaluation_ms;
        if snap_preview_ms >= 1.0 {
            crate::perf_record!(
                "[perf] snap-preview {snap_preview_ms:.2}ms query={candidate_ms:.2}ms evaluate={evaluation_ms:.2}ms wires={} features={feature_count}",
                snap_candidates.len(),
            );
        }
    }
}
