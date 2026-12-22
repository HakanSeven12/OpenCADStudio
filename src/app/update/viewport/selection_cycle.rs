//! Which objects selection cycling steps through, and how long the object it
//! lit stays the one a click picks.

use super::*;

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

    /// Whether the object lit by the cycle is still the one to pick at
    /// `cursor` (canvas pixels): the cursor is within the pick box of where
    /// the cycle started, and the view and the drawing are the same.
    pub(in crate::app) fn selection_cycle_holds(&self, i: usize, cursor: Point) -> bool {
        let tab = &self.tabs[i];
        self.status_ui.cycle_badge.is_some()
            && self.selection_ui.lit_cycle.is_some_and(|lit| {
                lit.tab_id == tab.id
                    && lit.camera_generation == tab.scene.epochs.camera_generation
                    && lit.geometry_epoch == tab.scene.epochs.geometry_epoch
                    && lit.point.distance(cursor)
                        <= crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)
            })
    }
}
