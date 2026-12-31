//! Which objects and vertices selection cycling steps through, and how long
//! the one it lit stays the one a click picks.

use super::*;
use crate::app::CycleVertex;
use crate::scene::model::object::GripDef;

/// Whether `grip` is a vertex of `entity`: an end of a line or an arc, or a
/// vertex of a polyline. Those are the grips with dimensions (DYNDIGRIP) that
/// move one point.
fn is_vertex(entity: &document::EntityType, grip: &GripDef) -> bool {
    use document::entities::{CenterLineAssociation, CenterMarkAssociation};
    match entity {
        // The grips of a centre line or centre mark sit elsewhere.
        document::EntityType::Line(line) => {
            let xdata = &line.common.extended_data;
            grip.id <= 1
                && CenterLineAssociation::read(xdata).is_none()
                && CenterMarkAssociation::read(xdata).is_none()
        }
        document::EntityType::Arc(_) => matches!(grip.id, 1 | 2),
        document::EntityType::LwPolyline(pline) => {
            grip.id < pline.vertices.len() && !crate::entities::lwpolyline::is_revision_cloud(pline)
        }
        _ => false,
    }
}

impl OpenCADStudio {
    /// Every selectable object under the cursor, the one a plain click takes
    /// first: wires, texts and mesh faces, then hatches, blocks by their
    /// hatches, and solids. The members of a group that is picked whole count
    /// once, at the nearest one.
    pub(in crate::app) fn overlapping_objects(
        &self,
        i: usize,
        p: Point,
        context: crate::command::PointPickContext,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
        candidate_handles: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Vec<Handle> {
        let crate::command::PointPickContext {
            view,
            eye,
            bounds,
            aperture_px,
        } = context;
        let scene = &self.tabs[i].scene;
        let draw_depth = scene.draw_depth_map();
        let mut hits: Vec<Handle> = scene::pick::hit_test::click_hits_all(
            p,
            candidates,
            view,
            eye,
            bounds,
            scene.lineweights_shown(),
            aperture_px,
        )
        .into_iter()
        .filter_map(Scene::handle_from_wire_name)
        .collect();
        hits.extend(scene::pick::hit_test::hatch_hits_all(
            p,
            &scene.visible_hatches_for_click(candidate_handles),
            view,
            eye,
            bounds,
            aperture_px,
            &draw_depth,
        ));
        hits.extend(scene::pick::hit_test::insert_hatch_hits_all(
            p,
            scene.insert_hatches_for_click().as_ref(),
            view,
            eye,
            bounds,
            aperture_px,
            &draw_depth,
            candidate_handles,
        ));
        hits.extend(scene.solid_hits_all(
            p,
            view,
            eye,
            bounds,
            candidate_handles,
            aperture_px,
            !self.tabs[i].wireframe,
        ));
        // Of objects at the same distance a click takes the one drawn on top,
        // which the distances above cannot tell.
        if hits.len() > 1 {
            let top = self.selection_click_hit(
                i,
                p,
                context,
                candidates,
                candidate_handles,
                None,
                0.0,
                0.0,
            );
            hits.splice(0..0, top);
        }
        let mut seen = rustc_hash::FxHashSet::default();
        hits.retain(|&handle| {
            if seen.contains(&handle)
                || !scene.passes_selection_filter(handle)
                || scene.session.is_reference_only(handle)
            {
                return false;
            }
            seen.extend(scene.handles_expanded_for_selectable_groups(&[handle]));
            true
        });
        hits
    }

    /// How far from the cursor the cycle reaches a vertex, in pixels: the pick
    /// box or the size of a grip, whichever is larger.
    pub(in crate::app) fn cycle_vertex_reach(&self) -> f32 {
        crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)
            .max(f32::from(self.theme.model_space.grip_size))
    }

    /// The vertices in reach of the cursor at `p`, the nearest first. Those at
    /// the same place follow the order of `hits`, the objects of the cycle.
    /// Only the vertices a click could take: not those of an object that
    /// shows no grips of its own once it is selected. `pane` is where the
    /// pane `p` is in starts on the canvas.
    pub(in crate::app) fn vertices_in_reach(
        &self,
        i: usize,
        p: Point,
        pane: iced::Vector,
        context: crate::command::PointPickContext,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
        hits: &[Handle],
    ) -> Vec<CycleVertex> {
        let scene = &self.tabs[i].scene;
        let selected = &scene.session.selection_set.selected;
        let limit = usize::try_from(self.prefs.grip_object_limit).unwrap_or(0);
        let shows_grips = |handle: Handle| {
            let count = if selected.contains(&handle) {
                selected.len()
            } else if self.prefs.pick_add {
                selected.len() + 1
            } else {
                1
            };
            (limit == 0 || count <= limit)
                && scene
                    .handles_expanded_for_selectable_groups(&[handle])
                    .len()
                    == 1
        };
        let reach = self.cycle_vertex_reach();
        let mut owners: Vec<Handle> = candidates
            .iter()
            .filter_map(|wire| Scene::handle_from_wire_name(&wire.name))
            .collect();
        owners.sort_unstable_by_key(Handle::value);
        owners.dedup();
        owners.sort_by_key(|owner| {
            hits.iter()
                .position(|hit| hit == owner)
                .unwrap_or(hits.len())
        });
        let mut found: Vec<(f32, CycleVertex)> = Vec::new();
        for handle in owners {
            let Some(entity) = scene.session.document.get_entity(handle) else {
                continue;
            };
            if !matches!(
                entity,
                document::EntityType::Line(_)
                    | document::EntityType::Arc(_)
                    | document::EntityType::LwPolyline(_)
            ) {
                continue;
            }
            // Empty for an object that cannot be edited.
            let near = self
                .entity_grips_for(i, handle)
                .unwrap_or_default()
                .into_iter()
                .filter(|grip| is_vertex(entity, grip))
                .filter_map(|grip| {
                    let at = scene::pick::grip::project_rte(
                        grip.world,
                        context.view,
                        context.eye,
                        context.bounds,
                    )?;
                    let at = Point::new(at.x, at.y);
                    let distance = at.distance(p);
                    (distance <= reach).then_some((
                        distance,
                        CycleVertex {
                            handle,
                            grip_id: grip.id,
                            screen: at + pane,
                            part: None,
                        },
                    ))
                });
            let before = found.len();
            found.extend(near);
            if found.len() > before
                && !(scene.passes_selection_filter(handle) && shows_grips(handle))
            {
                found.truncate(before);
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, vertex)| vertex).collect()
    }

    /// The parts under a held Ctrl at the pane point `p`: the one a click
    /// takes first, then the others it could be, of every object there.
    pub(in crate::app) fn parts_in_reach(&mut self, i: usize, p: Point, bounds: iced::Rectangle) -> Vec<CycleVertex> {
        let first = self.path_part_under(i, p, bounds).0.or_else(|| self.body_part_under(i, p, bounds));
        let Some((handle, key, at)) = first else {
            return Vec::new();
        };
        let mut found = vec![(handle, key, at)];
        let near = self.cursor_model_point(i, &None, p, bounds);
        for (handle, key, at) in self.all_parts_under(i, p, bounds, near) {
            if !found.iter().any(|(other, part, _)| (*other, *part) == (handle, key)) {
                found.push((handle, key, at));
            }
        }
        found
            .into_iter()
            .map(|(handle, key, at)| CycleVertex { handle, grip_id: key as usize, screen: p, part: Some(at) })
            .collect()
    }

    /// Whether the parts found under Ctrl are still those at `cursor`.
    pub(in crate::app) fn cycle_parts_hold(&self, i: usize, cursor: Point) -> bool {
        let tab = &self.tabs[i];
        let epochs = &tab.scene.epochs;
        !self.status_ui.cycle_parts.is_empty()
            && tab.active_cmd.is_none()
            && self.status_ui.cycle_vertices_at == (epochs.camera_generation, epochs.geometry_epoch)
            && self.status_ui.cycle_point.is_some_and(|(id, point)| {
                id == tab.id
                    && point.distance(cursor) <= crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)
            })
    }

    /// What the cycle steps through: the objects under the cursor, then the
    /// vertices in reach of it. The vertices are left out while a command
    /// runs, and once the view or the drawing they were found in has changed.
    pub(in crate::app) fn selection_cycle_steps(
        &self,
        i: usize,
    ) -> Vec<(Handle, Option<CycleVertex>)> {
        let tab = &self.tabs[i];
        let epochs = &tab.scene.epochs;
        let vertices = tab.active_cmd.is_none()
            && self.status_ui.cycle_vertices_at
                == (epochs.camera_generation, epochs.geometry_epoch);
        if vertices && !self.status_ui.cycle_parts.is_empty() {
            return self.status_ui.cycle_parts.iter().map(|&part| (part.handle, Some(part))).collect();
        }
        let objects = self.status_ui.cycle_hits.iter().map(|&hit| (hit, None));
        let vertices = (self.status_ui.cycle_vertices.iter())
            .filter(|_| vertices)
            .map(|&vertex| (vertex.handle, Some(vertex)));
        objects.chain(vertices).collect()
    }

    /// The vertex a click at the cursor takes: the one the cycle lit.
    pub(in crate::app) fn lit_cycle_vertex(&self, i: usize) -> Option<CycleVertex> {
        let vertex = self.selection_ui.lit_cycle?.vertex?;
        let cursor = {
            let selection = self.tabs[i].scene.selection.borrow();
            (!selection.input.pointer_away)
                .then_some(selection.input.last_move_pos)
                .flatten()?
        };
        self.selection_cycle_holds(i, cursor).then_some(vertex)
    }

    /// The click on a lit vertex: select its object and pick up its grip, that
    /// one alone even where others lie on it. Shift+click only leaves the grip
    /// hot, as on a grip that shows.
    pub(in crate::app) fn take_cycle_vertex(
        &mut self,
        i: usize,
        vertex: CycleVertex,
        press: Point,
    ) {
        let CycleVertex {
            handle, grip_id, ..
        } = vertex;
        self.selection_ui.lit_cycle = None;
        if let Some(at) = vertex.part {
            self.status_ui.cycle_point = None;
            self.status_ui.cycle_parts.clear();
            // Picking a part hands nothing on.
            let _ = self.take_sub_part(i, handle, grip_id as u32, at, false);
            return;
        }
        self.tabs[i].scene.set_hover_highlight(None);
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .clear_left_selection_gesture();
        let set = &self.tabs[i].scene.session.selection_set.selected;
        if !set.contains(&handle) {
            self.commit_point_selection(i, handle, false, false);
        }
        self.refresh_selected_grips();
        let tab = &mut self.tabs[i];
        let grip = (tab.selected_grip_handles.iter())
            .zip(&tab.selected_grips)
            .find(|(owner, grip)| **owner == handle && grip.id == grip_id)
            .map(|(_, grip)| (grip.is_midpoint, grip.world));
        let Some((is_translate, world)) = grip else {
            return;
        };
        if self.keys.shift_down {
            tab.hot_grips.insert((handle, grip_id));
            return;
        }
        // Hot on its own, the grip leaves out those at the same place.
        tab.hot_grips.clear();
        tab.hot_grips.insert((handle, grip_id));
        let edit = self.grip_edit_for_hit(i, handle, grip_id, is_translate, world);
        self.tabs[i].hot_grips.clear();
        // The badge goes with the cycle: the click has chosen.
        self.status_ui.cycle_point = None;
        self.engage_grip(i, edit, press);
    }

    /// Where the badge for overlapping objects shows (canvas pixels): at the
    /// cursor. While the cursor moves, the badge keeps to it until the next
    /// hover pick tells whether objects still overlap there, as the rollover
    /// highlight does.
    pub(in crate::app) fn selection_cycle_badge(&self, i: usize) -> Option<Point> {
        let tab = &self.tabs[i];
        let cursor = {
            let selection = tab.scene.selection.borrow();
            (!selection.input.pointer_away)
                .then_some(selection.input.last_move_pos)
                .flatten()?
        };
        let (id, found_at) = self.status_ui.cycle_point?;
        let pick_due = || {
            let epochs = &tab.scene.epochs;
            self.status_ui.cycle_vertices_at == (epochs.camera_generation, epochs.geometry_epoch)
                && (self.pointer_pulses.hover_dwell.as_ref()).is_some_and(|dwell| dwell.tab == i)
        };
        (self.status_ui.cycle_hits.len() >= 2
            && id == tab.id
            && (found_at == cursor || self.selection_cycle_holds(i, cursor) || pick_due()))
        .then_some(cursor)
    }

    /// Whether what the cycle lit is still what to pick at `cursor` (canvas
    /// pixels): the cursor is within the pick box of where the cycle started,
    /// and the view and the drawing are the same. A vertex is not for a
    /// command that has started since.
    pub(in crate::app) fn selection_cycle_holds(&self, i: usize, cursor: Point) -> bool {
        let tab = &self.tabs[i];
        self.status_ui.cycle_point.is_some()
            && self.selection_ui.lit_cycle.is_some_and(|lit| {
                lit.tab_id == tab.id
                    && lit.camera_generation == tab.scene.epochs.camera_generation
                    && lit.geometry_epoch == tab.scene.epochs.geometry_epoch
                    && (lit.vertex.is_none() || tab.active_cmd.is_none())
                    && lit.point.distance(cursor)
                        <= crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)
            })
    }
}
