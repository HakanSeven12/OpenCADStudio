//! The rollover: what a cursor at rest is over, and how that shows.

use super::*;
use super::super::util::*;
use crate::command::PointPickContext;
use crate::scene::pick::interaction_index::InteractionCandidates;

/// One pick under a resting cursor.
struct HoverPick<'a> {
    i: usize,
    /// The cursor in the pane.
    p: Point,
    /// The cursor on the whole canvas.
    cursor: Option<Point>,
    edit_cam: &'a Option<crate::scene::view::camera::Camera>,
    context: PointPickContext,
    candidates: &'a InteractionCandidates,
    /// The command takes an object and reads the hover only at rest.
    deferred_command: bool,
    /// Too many candidates for a wire sweep on the UI thread.
    over_cap: bool,
    can_cycle: bool,
    /// The object that the selection cycle lit and still holds.
    held: Option<Handle>,
}

/// Milliseconds spent per kind of hit test.
#[derive(Default)]
struct HoverTimes {
    handles: f64,
    wire: f64,
    hatch: f64,
    insert: f64,
    solid: f64,
}

impl HoverTimes {
    fn record(&self, candidate_ms: f64, candidate_count: usize) {
        let HoverTimes { handles, wire, hatch, insert, solid } = self;
        crate::perf_record!(
            "[perf] hover-detail       query={candidate_ms:.1} handles={handles:.1} wire={wire:.1} hatch={hatch:.1} insert={insert:.1} solid={solid:.1} candidates={candidate_count}",
        );
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn on_hover_dwell_tick(&mut self) -> Task<Message> {
        let Some(dwell) = self.hover_dwell_due() else {
            return Task::none();
        };
        let i = dwell.tab;
        let hover_started = Instant::now();
        self.push_ucs_to_cmd(i);
        self.push_modifier_keys_to_cmd(i);
        let deferred_command = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.needs_entity_pick() && command.presspull().is_some_and(|c| c.entity_pick_deferred_hover())
        });
        let is_gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        let navigating = self.tabs[i].scene.selection.borrow().input.middle_down;
        if (self.tabs[i].active_cmd.is_some() && !deferred_command && !is_gathering) || navigating {
            self.clear_navigation_hover(i);
            return Task::none();
        }
        let cursor = self.tabs[i].scene.selection.borrow().input.last_move_pos;
        self.constraint_ui.constraint_glyph_tooltip =
            cursor.and_then(|point| self.constraint_glyph_under(i, point).map(|(kind, _)| kind));
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: dwell.tile_size.0,
            height: dwell.tile_size.1,
        };
        let p = dwell.point;
        // Inside a viewport, hover-pick through the viewport camera +
        // model wires so the rollover highlights the entity under the
        // cursor (dwell.point / dwell.tile_size are already pane-local).
        let canvas_sz = self.tabs[i].scene.selection.borrow().view.vp_size;
        let edit_cam = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas_sz)
            .map(|(cam, _)| cam);
        let (view_rot, eye, all_wires) = self.pick_view(i, &edit_cam, bounds);
        if let Some(task) =
            self.prepare_interaction_index_task(i, Arc::clone(&all_wires.wires), bounds.height)
        {
            // InteractionIndexReady wakes the main window. Keep the pick
            // armed, but don't have each redraw ask for another frame while
            // waiting. In particular a layer toggle can take longer to draw
            // than the worker takes to finish the previous view's index.
            self.interaction_index.waiting_hover_since = Some(dwell.last_move_at);
            return task;
        }
        // The same while a tilted view's projected search is still being
        // built: picking now would build it here (~350 ms on a large sheet).
        if self.tabs[i].scene.projected_pick_pending(&all_wires.wires) {
            return Task::none();
        }
        let hover_world = self.cursor_model_point(i, &edit_cam, p, bounds);
        let candidate_started = Instant::now();
        let hover_candidates = self.tabs[i].scene.interaction_hover_candidates_near(
            all_wires,
            hover_world,
            view_rot,
            eye,
            bounds,
            (crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) * 2.0)
                .max(self.cycle_vertex_reach()),
        );
        let candidate_ms = candidate_started.elapsed().as_secs_f64() * 1000.0;
        let candidate_count = hover_candidates.len();
        // A pathological draw (tens of thousands of segments inside the pick
        // aperture) would still cost more than a hover highlight is worth;
        // skip the wire test rather than stall the UI thread (#3339). Click
        // picks keep their full sweep — a deliberate user action earns it.
        let over_cap = candidate_count > crate::app::HOVER_CANDIDATE_CAP;
        let can_cycle = self.selection_ui.selection_cycling > 0
            && !over_cap
            && (is_gathering || (self.tabs[i].active_cmd.is_none() && self.prefs.pick_first));
        // The object the cycle lit stays lit over a small move: the list under
        // the cursor is the one the next step goes on with.
        let held = cursor
            .filter(|&cursor| {
                (can_cycle || !self.status_ui.cycle_parts.is_empty()) && self.selection_cycle_holds(i, cursor)
            })
            .and(self.selection_ui.lit_cycle)
            .map(|lit| lit.handle);
        let hover = HoverPick {
            i,
            p,
            cursor,
            edit_cam: &edit_cam,
            context: PointPickContext {
                view: view_rot,
                eye,
                bounds,
                aperture_px: crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
            },
            candidates: &hover_candidates,
            deferred_command,
            over_cap,
            can_cycle,
            held,
        };
        let (hovered, times) = self.hover_hit(&hover);
        if deferred_command {
            self.preview_deferred_hover(&hover, hovered, hover_world);
            return Task::none();
        }
        let hovered = self.light_hovered(&hover, hovered);
        // Record what this settled pick saw so this tick's quad poll can
        // skip an identical repetition while the cursor rests (see the skip
        // gate at the top; the tokens are the pick's own inputs).
        self.quad_menu.quad_dwell_pick = Some(crate::app::QuadDwellPick {
            tab: i,
            point: p,
            move_seq: self.pointer_pulses.hover_move_seq,
            geometry_epoch: self.tabs[i].scene.epochs.geometry_epoch,
            camera_generation: self.tabs[i].scene.epochs.camera_generation,
            selection_preview: self.theme.model_space.selection_preview,
            pick_box: self.prefs.pick_box,
        });
        // The quad cursor menu's hover dwell (docs/quad-menu.md §3.4) feeds
        // off this authoritative settled pick: `rest_ms` is how long the
        // cursor has been resting, so a dwell that already crossed the
        // configured delay opens the quad at once. While the quad's own
        // delay is still counting, the tick re-arms itself — a cursor that
        // rests forever generates no move events, and without the re-arm a
        // delay beyond this tick would never be crossed.
        self.quad_hover_step(i, p, dwell.last_move_at.elapsed().as_millis() as u64);
        self.rollover_rest(i);
        if self.quad_hover_counting() {
            // Restart the dwell clock so polling happens at the original
            // rollover cadence (a tick every HOVER_DWELL_MS), not every
            // frame; a cancellation on the next move re-arms from the move.
            self.restart_hover_dwell(&dwell);
        } else {
            self.pointer_pulses.hover_dwell = None;
        }
        let gap = std::time::Duration::from_millis(crate::app::SNAP_MOVING_MS)
            .max(hover_started.elapsed() * 4);
        self.pointer_pulses.hover_pick_due = Instant::now() + gap;
        let hover_ms = hover_started.elapsed().as_secs_f64() * 1000.0;
        if crate::perf::enabled() && hover_ms >= 5.0 {
            times.record(candidate_ms, candidate_count);
            crate::perf_record!(
                "[perf] hover-dwell        {:>7.1}ms wires={} hit={}",
                hover_ms,
                self.tabs[i].scene.tessellation.last_tess_wires.get(),
                hovered.is_some(),
            );
        }
        Task::none()
    }

    /// The dwell whose pick is due now.
    fn hover_dwell_due(&mut self) -> Option<crate::app::HoverDwell> {
        let dwell = self.pointer_pulses.hover_dwell.clone()?;
        let dwell_ms = crate::app::HOVER_DWELL_MS;
        let now = Instant::now();
        if now.duration_since(dwell.last_move_at).as_millis() < dwell_ms
            && now < self.pointer_pulses.hover_pick_due
        {
            return None;
        }
        let i = dwell.tab;
        // Re-check the gate — drag / command may have started
        // between the move that armed the dwell and this tick.
        if i >= self.tabs.len() || i != self.active_tab || self.editing_text_without_pick(i) {
            self.pointer_pulses.hover_dwell = None;
            return None;
        }
        // A wheel zoom keeps the cursor still, so a dwell armed before the
        // zoom would otherwise fire mid-navigation and stall it with the
        // O(N) settled pick. The camera generation moved since the cursor
        // came to rest: restart the rest clock on the new view and pick
        // only once that has settled too (#3339).
        if self.tabs[i].scene.epochs.camera_generation != dwell.camera_generation {
            self.restart_hover_dwell(&dwell);
            return None;
        }
        if self.repeat_quad_hover(i, &dwell) {
            return None;
        }
        Some(dwell)
    }

    /// Starts the rest clock of `dwell` again, on the view as it is now.
    fn restart_hover_dwell(&mut self, dwell: &crate::app::HoverDwell) {
        self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
            last_move_at: Instant::now(),
            point: dwell.point,
            tile_size: dwell.tile_size,
            tab: dwell.tab,
            camera_generation: self.tabs[dwell.tab].scene.epochs.camera_generation,
        });
    }

    /// While the quad's own hover dwell is counting with no quad open
    /// (its configured delay is beyond the rollover's), re-running the
    /// whole settled pick below would repeat identically: none of its
    /// inputs moved since the last completed pick. Skip the O(N) sweep
    /// and only drive the quad step / re-arm (docs/quad-menu.md §3.4) —
    /// the sweep re-runs as soon as the cursor (move count) or a scene /
    /// camera pick token changed.
    fn repeat_quad_hover(&mut self, i: usize, dwell: &crate::app::HoverDwell) -> bool {
        if !self.quad_hover_counting() || self.tabs[i].active_cmd.is_some() {
            return false;
        }
        let unchanged = self.quad_menu.quad_dwell_pick.as_ref().is_some_and(|pick| {
            pick.tab == i
                && pick.point == dwell.point
                && pick.move_seq == self.pointer_pulses.hover_move_seq
                && pick.geometry_epoch == self.tabs[i].scene.epochs.geometry_epoch
                && pick.camera_generation == self.tabs[i].scene.epochs.camera_generation
                && pick.selection_preview == self.theme.model_space.selection_preview
                && pick.pick_box == self.prefs.pick_box
        });
        if !unchanged {
            return false;
        }
        let rest = dwell.last_move_at.elapsed().as_millis() as u64;
        self.quad_hover_step(i, dwell.point, rest);
        // The settled pick's re-arm discipline when it leaves the
        // dwell counting, applied here too: keep polling at the
        // rollover cadence until the quad opened or the rest
        // disqualified (a further move re-arms from the move).
        if self.quad_hover_counting() {
            self.restart_hover_dwell(dwell);
        } else {
            self.pointer_pulses.hover_dwell = None;
        }
        true
    }

    /// The object under the cursor. The order mirrors the click-selection pick
    /// so the rollover highlights every selectable object: wire → hatch →
    /// block-internal hatch → shaded 3D solid body.
    fn hover_hit(&mut self, hover: &HoverPick) -> (Option<Handle>, HoverTimes) {
        let &HoverPick { i, p, cursor, context, candidates, over_cap, can_cycle, held, .. } = hover;
        let PointPickContext { view: view_rot, eye, bounds, aperture_px } = context;
        let mut times = HoverTimes::default();
        // A wire hit resolves the usual rollover on its own. Asking for
        // handles first would also build the fill index of a newly entered
        // space, walking the drawing's block references in the middle of
        // navigation. Cycling still needs every overlapping object.
        let mut query_handles = |app: &Self| {
            let started = Instant::now();
            let handles = app.tabs[i].scene.interaction_candidate_handles(candidates);
            times.handles = started.elapsed().as_secs_f64() * 1000.0;
            handles
        };
        // Ctrl let go over the parts it showed: Tab goes on stepping through
        // them there.
        let parts_hold = !self.keys.ctrl_down && cursor.is_some_and(|cursor| self.cycle_parts_hold(i, cursor));
        let gather_hits = held.is_none() && !parts_hold;
        let queried_for_cycle = gather_hits && can_cycle;
        let mut candidate_handles = if queried_for_cycle {
            query_handles(self)
        } else {
            None
        };
        let wire_started = Instant::now();
        if gather_hits {
            self.gather_hover_cycle(hover, candidate_handles.as_ref());
        }
        let mut hovered = if held.is_some() {
            held
        } else if over_cap {
            None
        } else {
            scene::pick::hit_test::click_hit(
                p,
                candidates,
                PaneView { bounds, view_rot, eye },
                self.tabs[i].scene.lineweights_shown(),
                aperture_px,
                &self.tabs[i].scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name)
        };
        times.wire = wire_started.elapsed().as_secs_f64() * 1000.0;
        if over_cap && crate::perf::enabled() {
            crate::perf_record!(
                "[perf] hover-capped   candidates={} wire sweep skipped",
                candidates.len()
            );
        }
        // None can also be the result of a query (unindexed wires).
        // Preserve that fallback without issuing the query a second time.
        if hovered.is_none() && !queried_for_cycle {
            candidate_handles = query_handles(self);
        }
        if hovered.is_none() {
            let started = Instant::now();
            hovered = scene::pick::hit_test::click_hit_hatch(
                p,
                &self.tabs[i]
                    .scene
                    .visible_hatches_for_click(candidate_handles.as_ref()),
                PaneView { bounds, view_rot, eye },
                aperture_px,
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            );
            times.hatch = started.elapsed().as_secs_f64() * 1000.0;
        }
        if hovered.is_none() {
            let started = Instant::now();
            hovered = scene::pick::hit_test::click_hit_insert_hatch(
                p,
                self.tabs[i].scene.insert_hatches_for_click().as_ref(),
                PaneView { bounds, view_rot, eye },
                aperture_px,
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            );
            times.insert = started.elapsed().as_secs_f64() * 1000.0;
        }
        if hovered.is_none() {
            let started = Instant::now();
            hovered = self.hover_solid_hit(hover, candidate_handles.as_ref());
            times.solid = started.elapsed().as_secs_f64() * 1000.0;
        }
        (hovered, times)
    }

    /// The solid under the cursor.
    fn hover_solid_hit(
        &self,
        hover: &HoverPick,
        candidate_handles: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Option<Handle> {
        let &HoverPick { i, p, context, deferred_command, .. } = hover;
        let PointPickContext { view: view_rot, eye, bounds, aperture_px } = context;
        if deferred_command {
            self.tabs[i]
                .scene
                .solid_click_hit(p, view_rot, eye, bounds, candidate_handles)
                .or_else(|| {
                    self.tabs[i].scene.solid_edge_hover_hit(
                        p,
                        view_rot,
                        eye,
                        bounds,
                        candidate_handles,
                        aperture_px,
                    )
                })
        } else {
            self.solid_select_hit(
                i,
                p,
                PaneView { bounds, view_rot, eye },
                candidate_handles,
                aperture_px,
            )
        }
    }

    /// Lists what the selection cycle can step through at the cursor.
    fn gather_hover_cycle(
        &mut self,
        hover: &HoverPick,
        candidate_handles: Option<&rustc_hash::FxHashSet<Handle>>,
    ) {
        let &HoverPick { i, p, cursor, context, candidates, over_cap, can_cycle, .. } = hover;
        let hits = if can_cycle {
            self.overlapping_objects(i, p, context, candidates, candidate_handles)
        } else {
            Vec::new()
        };
        // A command that gathers objects has no use for their vertices.
        let vertices = match cursor {
            Some(cursor) if can_cycle && self.tabs[i].active_cmd.is_none() => {
                let pane = cursor - p;
                self.vertices_in_reach(i, p, pane, context, candidates, &hits)
            }
            _ => Vec::new(),
        };
        self.status_ui.cycle_point = cursor
            .filter(|_| hits.len() >= 2 || !vertices.is_empty())
            .map(|point| (self.tabs[i].id, point));
        self.status_ui.cycle_hits = hits;
        self.status_ui.cycle_vertices = vertices;
        self.status_ui.cycle_parts.clear();
        if self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() && !over_cap {
            let parts = self.parts_in_reach(i, p, context.bounds);
            if parts.len() >= 2 {
                self.status_ui.cycle_parts = parts;
                self.status_ui.cycle_point = cursor.map(|point| (self.tabs[i].id, point));
            }
        }
        let epochs = &self.tabs[i].scene.epochs;
        self.status_ui.cycle_vertices_at = (epochs.camera_generation, epochs.geometry_epoch);
        self.selection_ui.lit_cycle = None;
    }

    /// Shows what the running command would do with the object at rest under
    /// the cursor.
    fn preview_deferred_hover(
        &mut self,
        hover: &HoverPick,
        hovered: Option<Handle>,
        hover_world: glam::DVec3,
    ) {
        let &HoverPick { i, p, edit_cam, context, .. } = hover;
        let PointPickContext { view: view_rot, eye, bounds, .. } = context;
        let surface_point = hovered.and_then(|handle| {
            self.solid_pick_point(i, handle, edit_cam, p, PaneView { bounds, view_rot, eye })
                .or_else(|| self.profile_pick_point(i, handle, edit_cam, p, bounds))
        });
        let point = surface_point.unwrap_or(hover_world);
        let is_solid = hovered.is_some_and(|handle| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Solid3D(_)),
            )
        });
        // An aperture may catch an edge beside, rather than on, a face.
        // Never send its XY-plane fallback as a 3D face pick.
        if is_solid && surface_point.is_none() {
            self.tabs[i].scene.set_hover_highlight(None);
            self.tabs[i].scene.clear_preview_wire();
            self.pointer_pulses.hover_dwell = None;
            return;
        }
        let handles = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| {
                matches!(entity, document::EntityType::Solid3D(_))
                    .then_some(entity.common().handle)
            })
            .collect::<Vec<_>>();
        self.tabs[i].scene.restore_solid_models(&handles);
        let show = (self.theme.model_space.selection_preview & 2) != 0;
        let previews = if show {
            let tab = &mut self.tabs[i];
            tab.active_cmd
                .as_mut()
                .map(|command| command.presspull_mut().map_or(Vec::new(), |c| c.on_deferred_entity_hover(&tab.scene, hovered, point)))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.tabs[i].scene.set_hover_highlight(None);
        self.tabs[i].scene.set_preview_wires(previews);
        self.pointer_pulses.hover_dwell = None;
    }

    /// Lights the object, part or area that a click would take. Returns the
    /// object, if it is one.
    fn light_hovered(&mut self, hover: &HoverPick, mut hovered: Option<Handle>) -> Option<Handle> {
        let &HoverPick { i, p, context, over_cap, held, .. } = hover;
        let bounds = context.bounds;
        // A click drops what the selection filter (or PICKLOCKED) leaves out, so
        // the rollover must not light it either.
        hovered = hovered.filter(|&h| self.tabs[i].scene.passes_selection_filter(h));
        let preview_enabled = if self.tabs[i].active_cmd.is_none() {
            (self.theme.model_space.selection_preview & 1) != 0
        } else {
            (self.theme.model_space.selection_preview & 2) != 0
        };
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_options().is_some_and(|c| c.selection_rejects_locked_layers()))
        {
            if let Some(h) = hovered {
                if self.tabs[i].scene.is_layer_locked(h) {
                    hovered = None;
                }
            }
        }
        // Ctrl held with no command running, or SUbobject mode at a prompt:
        // the part a Ctrl+click would pick glows, not the whole object. What
        // the cycle lit stays lit.
        let picks_parts = self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() || self.subobject_mode();
        let lit_part = self
            .selection_ui
            .lit_cycle
            .filter(|_| held.is_some())
            .and_then(|lit| lit.vertex.filter(|vertex| vertex.part.is_some()).map(|vertex| (lit.handle, vertex.grip_id as u32)));
        let mut part = lit_part;
        let mut boundary = None;
        if part.is_none() && held.is_none() && preview_enabled && picks_parts && !over_cap {
            let (path, hit) = self.path_part_under(i, p, bounds);
            let body = path.is_none().then(|| self.body_part_under(i, p, bounds)).flatten();
            let on_face = match &body {
                Some((_, key, _)) => crate::scene::is_face_part(*key),
                None => hit.is_none(),
            };
            part = path.or(body).map(|(handle, key, _)| (handle, key));
            if on_face && self.tabs[i].active_cmd.is_none() {
                boundary = self.boundary_under(i, p, bounds);
            }
        }
        if boundary.is_some() {
            part = None;
        }
        self.tabs[i].scene.set_part_hover(part);
        if part.is_none() {
            self.tabs[i].scene.set_boundary_hover(boundary.as_ref().map_or(&[], |picked| &picked.outline));
        }
        if part.is_some() || boundary.is_some() {
            hovered = None;
        }
        if held.is_some() {
            // What the user stepped to shows with the rollover off too.
            self.tabs[i].scene.set_hover_highlight(hovered);
        } else if preview_enabled {
            let filter = self.theme.model_space.preview_filter;
            let lit = hovered.filter(|&h| !preview_filtered(&self.tabs[i].scene, h, filter));
            self.tabs[i].scene.set_hover_highlight(lit);
        } else {
            self.tabs[i].scene.set_hover_highlight(None);
        }
        hovered
    }
}

/// Whether PREVIEWFILTER `filter` keeps the rollover off object `handle`: a
/// reference (2), a table (4), multiline text (8), a hatch (16) or a group
/// member (32) (#5346). Locked layers (1) follow PICKLOCKED, as picking does.
fn preview_filtered(scene: &crate::scene::Scene, handle: document::Handle, filter: u8) -> bool {
    use document::EntityType;
    if filter == 0 {
        return false;
    }
    let document = &scene.session.document;
    let Some(entity) = document.get_entity(handle) else {
        return false;
    };
    let reference = || match entity {
        EntityType::Insert(insert) => document
            .block_records
            .get(&insert.block_name)
            .is_some_and(|record| record.flags.is_xref || record.flags.is_xref_overlay),
        _ => false,
    };
    (filter & 2 != 0 && reference())
        || (filter & 4 != 0 && matches!(entity, EntityType::Table(_)))
        || (filter & 8 != 0 && matches!(entity, EntityType::MText(_)))
        || (filter & 16 != 0 && matches!(entity, EntityType::Hatch(_)))
        || (filter & 32 != 0 && scene.handles_expanded_for_selectable_groups(&[handle]).len() > 1)
}
