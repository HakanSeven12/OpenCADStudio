//! The session-only reveal of a saved selection set's members: while the
//! Selection Sets palette's "Show hidden and locked" is on, the picked set's
//! members draw (faded) although their state hides them, and can be picked
//! and edited although their layer is locked. Never saved, no undo step.

use super::*;

impl Scene {
    /// True when `handle` is a revealed member. Tests the empty set first, so
    /// the checks that call it cost nothing while nothing is revealed.
    pub fn is_revealed(&self, handle: Handle) -> bool {
        let revealed = &self.session.visibility.revealed;
        !revealed.is_empty() && revealed.contains(&handle)
    }

    /// Reveal exactly `handles`. Only the handles that change are redrawn;
    /// the document, the undo recording and the modified state do not change.
    pub fn set_revealed(&mut self, handles: &[Handle]) {
        let desired: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        if desired == self.session.visibility.revealed {
            return;
        }
        let changes: Vec<_> = self
            .session
            .visibility
            .revealed
            .symmetric_difference(&desired)
            .copied()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.session.visibility.revealed = desired;
        // As `set_command_preview_hidden`: visibility only, no edit bookkeeping.
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        if let Some(cache) = self.caches.dynamic_preview_cache.as_mut() {
            if cache.geometry_epoch == self.epochs.geometry_epoch {
                cache.geometry_epoch = epoch;
            }
        }
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        for (handle, _) in &changes {
            self.tessellation.tess_memo.borrow_mut().remove(handle);
            self.tessellation
                .resident_tess_memo
                .borrow_mut()
                .remove(handle);
        }
        self.push_geometry_delta(epoch, changes, false);
    }

    /// True when the state of `handle` hides it, the reveal left out: its
    /// layer is off, frozen or left out by LAYWALK, it is invisible, or
    /// HIDEOBJECTS or ISOLATEOBJECTS hides it.
    pub fn state_hides(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        let common = entity.common();
        common.invisible
            || self.session.visibility.object_isolation.hides(handle)
            || self.layer_hidden(&common.layer)
    }

    /// True when `handle` shows only because it is revealed: a plot, an
    /// export and an off-screen render leave it out, and the screen fades it.
    pub fn reveal_only(&self, handle: Handle) -> bool {
        self.is_revealed(handle) && self.state_hides(handle)
    }

    /// `layer_frozen_in` for the object `handle` on `layer`: a revealed
    /// object's layer is not hidden by LAYWALK; a viewport freeze still hides.
    pub(super) fn entity_layer_frozen_in(
        &self,
        handle: Handle,
        layer: &str,
        frozen: Option<&HashSet<Handle>>,
    ) -> bool {
        if !self.is_revealed(handle) {
            return self.layer_frozen_in(layer, frozen);
        }
        frozen.is_some_and(|frozen| {
            self.session
                .document
                .layers
                .get(layer)
                .is_some_and(|record| frozen.contains(&record.handle))
        })
    }

    /// `interaction_layer_frozen` for the object `handle` on `layer`, with the
    /// LAYWALK part left out for a revealed object.
    pub(super) fn entity_interaction_layer_frozen(&self, handle: Handle, layer: &str) -> bool {
        if !self.is_revealed(handle) {
            return self.interaction_layer_frozen(layer);
        }
        self.interaction_viewport_frozen_layers()
            .is_some_and(|frozen| {
                self.session
                    .document
                    .layers
                    .get(layer)
                    .is_some_and(|record| frozen.contains(&record.handle))
            })
    }

    /// `layer_hidden` for the object `handle` on `layer`: a revealed object's
    /// layer does not hide it.
    pub(super) fn entity_layer_hidden(&self, handle: Handle, layer: &str) -> bool {
        self.layer_hidden(layer) && !self.is_revealed(handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    /// `count` lines; line `n` runs from (0, 5n) to (10, 5n).
    fn lines(count: usize) -> (Scene, Vec<Handle>) {
        let mut scene = Scene::new();
        let handles = (0..count)
            .map(|row| {
                let y = row as f64 * 5.0;
                scene.add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(10.0, y, 0.0),
                )))
            })
            .collect();
        (scene, handles)
    }

    /// Put `handles` on a new layer `name` and set its flags with `flags`.
    fn on_layer(
        scene: &mut Scene,
        handles: &[Handle],
        name: &str,
        flags: impl FnOnce(&mut document::tables::Layer),
    ) {
        let mut layer = document::tables::Layer::new(name);
        flags(&mut layer);
        let _ = scene.session.document.layers.add(layer);
        for &handle in handles {
            scene
                .session
                .document
                .get_entity_mut(handle)
                .unwrap()
                .common_mut()
                .layer = name.to_string();
        }
        scene.bump_geometry();
    }

    fn drawn(scene: &Scene, handle: Handle) -> bool {
        scene
            .entity_wires()
            .iter()
            .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
    }

    #[test]
    fn a_revealed_member_on_a_frozen_layer_draws_and_can_be_picked() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "F", |l| l.flags.frozen = true);
        assert!(!drawn(&scene, h[0]) && !scene.entity_pickable(h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]));
        assert!(scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_member_on_an_off_layer_draws_and_can_be_picked() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "OFF", |l| l.flags.off = true);
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]) && scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_member_on_a_layer_the_walk_leaves_out_draws_and_can_be_picked() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "WALKED", |_| {});
        let zero = scene.session.document.layers.get("0").unwrap().handle;
        let space = scene.interaction_space_key_pub();
        scene.set_space_layer_walk(space, Some([zero].into_iter().collect()));
        scene.bump_geometry();
        assert!(!drawn(&scene, h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]) && scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_invisible_object_draws_and_can_be_picked() {
        let (mut scene, h) = lines(2);
        for &handle in &h {
            scene
                .session
                .document
                .get_entity_mut(handle)
                .unwrap()
                .common_mut()
                .invisible = true;
        }
        scene.bump_geometry();
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]) && scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_member_hidden_by_hideobjects_draws_and_can_be_picked() {
        let (mut scene, h) = lines(2);
        scene.select_entity(h[0], true);
        scene.select_entity(h[1], false);
        scene.hide_selected();
        assert!(!drawn(&scene, h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]) && scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_member_left_out_by_isolateobjects_draws_and_can_be_picked() {
        let (mut scene, h) = lines(3);
        scene.select_entity(h[2], false);
        scene.isolate_selected();
        assert!(!drawn(&scene, h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]) && scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
    }

    #[test]
    fn a_revealed_member_on_a_locked_layer_is_not_locked() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "L", |l| l.flags.locked = true);
        assert!(scene.is_layer_locked(h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(!scene.is_layer_locked(h[0]));
    }

    #[test]
    fn a_non_member_on_the_same_layers_stays_hidden_and_locked() {
        let (mut scene, h) = lines(4);
        on_layer(&mut scene, &h[..2], "F", |l| l.flags.frozen = true);
        on_layer(&mut scene, &h[2..], "L", |l| l.flags.locked = true);
        scene.set_revealed(&[h[0], h[2]]);
        assert!(!drawn(&scene, h[1]) && !scene.entity_pickable(h[1]));
        assert!(scene.is_layer_locked(h[3]));
    }

    #[test]
    fn a_layer_turned_off_or_locked_while_revealed_keeps_the_member_shown_and_editable() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "L", |_| {});
        scene.set_revealed(&[h[0]]);
        {
            let layer = scene.session.document.layers.get_mut("L").unwrap();
            layer.flags.off = true;
            layer.flags.locked = true;
        }
        scene.bump_geometry();
        assert!(drawn(&scene, h[0]) && !scene.is_layer_locked(h[0]));
        assert!(!drawn(&scene, h[1]) && scene.is_layer_locked(h[1]));
    }

    #[test]
    fn a_command_preview_still_hides_a_revealed_member() {
        let (mut scene, h) = lines(1);
        on_layer(&mut scene, &h, "F", |l| l.flags.frozen = true);
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]));
        scene.set_command_preview_hidden(&[h[0]]);
        assert!(!drawn(&scene, h[0]));
    }

    #[test]
    fn the_refedit_lock_is_not_revealed() {
        let (mut scene, h) = lines(2);
        scene.session.visibility.refedit_lock = true;
        scene.session.visibility.refedit_keep = Some([h[1]].into_iter().collect());
        assert!(scene.is_layer_locked(h[0]));
        scene.set_revealed(&[h[0]]);
        assert!(scene.is_layer_locked(h[0]));
    }

    #[test]
    fn set_revealed_takes_no_undo_step_and_leaves_the_drawing_unmodified() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h, "F", |l| l.flags.frozen = true);
        let before = scene.session.document.clone();
        scene.begin_undo_recording();
        scene.set_revealed(&h);
        scene.set_revealed(&[]);
        scene.set_revealed(&[h[1]]);
        assert!(scene
            .take_undo_recording()
            .is_none_or(|recording| recording.is_empty()));
        assert_eq!(scene.session.document, before);
    }

    #[test]
    fn an_unchanged_reveal_changes_nothing() {
        let (mut scene, h) = lines(2);
        let epoch = scene.epochs.geometry_epoch;
        scene.set_revealed(&[]);
        assert_eq!(scene.epochs.geometry_epoch, epoch);
        scene.set_revealed(&[h[0]]);
        let epoch = scene.epochs.geometry_epoch;
        assert_ne!(epoch, 0);
        scene.set_revealed(&[h[0]]);
        assert_eq!(scene.epochs.geometry_epoch, epoch);
    }

    #[test]
    fn a_document_replace_ends_the_reveal() {
        let (mut scene, h) = lines(1);
        scene.set_revealed(&h);
        scene.reset_transient_visibility();
        assert!(!scene.is_revealed(h[0]));
    }

    #[test]
    fn recall_counts_a_revealed_member_as_selectable() {
        let (mut scene, h) = lines(3);
        on_layer(&mut scene, &h[..1], "F", |l| l.flags.frozen = true);
        on_layer(&mut scene, &h[1..2], "L", |l| l.flags.locked = true);
        scene.display_settings.pick_locked = false;
        scene.save_named_selection("A", &h);
        assert_eq!(
            scene.named_selection_recall("A").unwrap().selectable,
            vec![h[2]]
        );
        scene.set_revealed(&h);
        assert_eq!(scene.named_selection_recall("A").unwrap().selectable, h);
    }

    #[test]
    fn a_revealed_hatch_on_a_frozen_layer_draws_its_fill() {
        let mut scene = Scene::new();
        let mut path = document::entities::BoundaryPath::new();
        for (a, b) in [
            ([0.0, 0.0], [10.0, 0.0]),
            ([10.0, 0.0], [10.0, 10.0]),
            ([10.0, 10.0], [0.0, 10.0]),
            ([0.0, 10.0], [0.0, 0.0]),
        ] {
            path.add_edge(document::entities::BoundaryEdge::Line(
                document::entities::LineEdge {
                    start: document::types::Vector2::new(a[0], a[1]),
                    end: document::types::Vector2::new(b[0], b[1]),
                },
            ));
        }
        let mut hatch = document::entities::Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        let handle = scene.add_entity(EntityType::Hatch(Box::new(hatch)));
        on_layer(&mut scene, &[handle], "F", |l| l.flags.frozen = true);
        let filled = |scene: &Scene| {
            scene
                .hatch_models_arc()
                .iter()
                .any(|model| model.entity == Some(handle))
        };
        assert!(!filled(&scene));
        scene.set_revealed(&[handle]);
        assert!(filled(&scene));
    }

    fn wire_color(scene: &Scene, handle: Handle) -> [f32; 4] {
        scene
            .entity_wires()
            .iter()
            .find(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
            .expect("a wire")
            .color
    }

    #[test]
    fn a_revealed_hidden_member_is_drawn_faded() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h[..1], "F", |l| l.flags.frozen = true);
        scene.set_revealed(&[h[0]]);
        let bg = scene.view_state.bg_color;
        let shown = wire_color(&scene, h[1]);
        assert_eq!(
            wire_color(&scene, h[0]),
            crate::scene::cache::block_cache::fade_toward_bg(shown, bg)
        );
    }

    #[test]
    fn a_revealed_member_that_shows_anyway_keeps_its_colour() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h[1..], "L", |l| l.flags.locked = true);
        let before = [wire_color(&scene, h[0]), wire_color(&scene, h[1])];
        scene.set_revealed(&h);
        assert_eq!([wire_color(&scene, h[0]), wire_color(&scene, h[1])], before);
    }

    #[test]
    fn the_offscreen_render_leaves_out_the_revealed_hidden_members() {
        let (mut scene, h) = lines(2);
        on_layer(&mut scene, &h[..1], "F", |l| l.flags.frozen = true);
        on_layer(&mut scene, &h[1..], "L", |l| l.flags.locked = true);
        scene.set_revealed(&h);
        let shown = |scene: &Scene, handle: Handle| {
            let entity = scene.session.document.get_entity(handle).unwrap();
            scene.entity_visible_for_offscreen(entity, false, None, None, None)
        };
        assert!(!shown(&scene, h[0]));
        assert!(shown(&scene, h[1]));
        scene.select_entity(h[1], true);
        scene.hide_selected();
        scene.set_revealed(&h);
        assert!(!shown(&scene, h[1]), "HIDEOBJECTS hides it off screen too");
        let (mut other, h) = lines(1);
        other.select_entity(h[0], true);
        other.hide_selected();
        let entity = other.session.document.get_entity(h[0]).unwrap();
        assert!(
            !other.entity_visible_for_offscreen(entity, false, None, None, None),
            "a hidden object that is not revealed"
        );
    }

    /// A solid square hatch from (0, 0) to (10, 10).
    fn square_hatch() -> EntityType {
        let mut path = document::entities::BoundaryPath::new();
        path.add_edge(document::entities::BoundaryEdge::Polyline(
            document::entities::PolylineEdge::new(
                [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
                    .into_iter()
                    .map(|p| document::types::Vector2::new(p[0], p[1]))
                    .collect(),
                true,
            ),
        ));
        let mut hatch = document::entities::Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        EntityType::Hatch(Box::new(hatch))
    }

    fn hide(scene: &mut Scene, handle: Handle) {
        scene.select_entity(handle, true);
        scene.hide_selected();
    }

    fn make_invisible(scene: &mut Scene, handle: Handle) {
        scene
            .session
            .document
            .get_entity_mut(handle)
            .unwrap()
            .common_mut()
            .invisible = true;
        scene.bump_geometry();
    }

    #[test]
    fn a_revealed_solid_shows_and_a_hidden_one_does_not() {
        // The check of top-level solids reads only the object's common data.
        let (mut scene, h) = lines(4);
        on_layer(&mut scene, &h[..2], "F", |l| l.flags.frozen = true);
        hide(&mut scene, h[2]);
        make_invisible(&mut scene, h[3]);
        scene.set_revealed(&[h[0]]);
        assert!(scene.mesh_entity_visible(h[0]));
        assert!(!scene.mesh_entity_visible(h[1]));
        assert!(!scene.mesh_entity_visible(h[2]));
        assert!(!scene.mesh_entity_visible(h[3]));
    }

    #[test]
    fn a_revealed_hatch_can_be_picked_and_a_hidden_one_cannot() {
        let mut scene = Scene::new();
        let h: Vec<Handle> = (0..4).map(|_| scene.add_entity(square_hatch())).collect();
        on_layer(&mut scene, &h[..2], "F", |l| l.flags.frozen = true);
        hide(&mut scene, h[2]);
        make_invisible(&mut scene, h[3]);
        scene.set_revealed(&[h[0]]);
        let pickable = scene.hatch_interaction_filter();
        assert!(pickable(h[0]));
        assert!(!pickable(h[1]), "frozen");
        assert!(!pickable(h[2]), "HIDEOBJECTS");
        assert!(!pickable(h[3]), "invisible");
    }

    #[test]
    fn a_hatch_that_hideobjects_hides_fills_only_when_revealed() {
        let mut scene = Scene::new();
        let handle = scene.add_entity(square_hatch());
        hide(&mut scene, handle);
        let filled = |scene: &Scene| {
            scene
                .hatch_models_arc()
                .iter()
                .any(|model| model.entity == Some(handle))
        };
        assert!(!filled(&scene));
        scene.set_revealed(&[handle]);
        assert!(filled(&scene));
    }

    #[test]
    fn a_revealed_block_reference_on_a_frozen_layer_draws() {
        use document::entities::Insert;
        let mut scene = Scene::new();
        let line = EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ));
        scene.define_block_raw("LINE", Vector3::new(0.0, 0.0, 0.0), vec![line]);
        let h: Vec<Handle> = (0..2)
            .map(|n| {
                scene.add_entity(EntityType::Insert(Insert::new(
                    "LINE",
                    Vector3::new(0.0, 20.0 * n as f64, 0.0),
                )))
            })
            .collect();
        on_layer(&mut scene, &h, "F", |l| l.flags.frozen = true);
        scene.set_revealed(&[h[0]]);
        assert!(drawn(&scene, h[0]));
        assert!(scene.entity_pickable(h[0]));
        assert!(!drawn(&scene, h[1]));
    }

    #[test]
    fn a_revealed_block_reference_on_a_frozen_layer_fills_on_screen() {
        use document::entities::Insert;
        let mut scene = Scene::new();
        scene.define_block_raw("FILLED", Vector3::new(0.0, 0.0, 0.0), vec![square_hatch()]);
        let h: Vec<Handle> = (0..2)
            .map(|n| {
                scene.add_entity(EntityType::Insert(Insert::new(
                    "FILLED",
                    Vector3::new(20.0 * n as f64, 0.0, 0.0),
                )))
            })
            .collect();
        on_layer(&mut scene, &h[1..], "F", |l| l.flags.frozen = true);
        let fills = |scene: &Scene| scene.hatch_models_arc().len();
        let plain = fills(&scene);
        assert!(plain > 0, "the plain reference fills");
        scene.set_revealed(&[h[1]]);
        assert!(fills(&scene) > plain, "the revealed reference fills too");
        scene.set_revealed(&[]);
        assert_eq!(fills(&scene), plain);
    }

    #[test]
    fn the_hatch_of_a_revealed_block_reference_can_be_picked() {
        use document::entities::Insert;
        let mut scene = Scene::new();
        scene.define_block_raw("FILLED", Vector3::new(0.0, 0.0, 0.0), vec![square_hatch()]);
        let h: Vec<Handle> = (0..4)
            .map(|n| {
                scene.add_entity(EntityType::Insert(Insert::new(
                    "FILLED",
                    Vector3::new(20.0 * n as f64, 0.0, 0.0),
                )))
            })
            .collect();
        on_layer(&mut scene, &h[..2], "F", |l| l.flags.frozen = true);
        hide(&mut scene, h[2]);
        scene.set_revealed(&[h[0]]);
        let hatches = scene.insert_hatches_for_click();
        assert!(hatches.contains_key(&h[0]));
        assert!(!hatches.contains_key(&h[1]), "frozen");
        assert!(!hatches.contains_key(&h[2]), "HIDEOBJECTS");
    }

    #[test]
    fn a_revealed_hatch_on_a_walked_out_layer_fills_and_can_be_picked() {
        let mut scene = Scene::new();
        let h: Vec<Handle> = (0..2).map(|_| scene.add_entity(square_hatch())).collect();
        on_layer(&mut scene, &h, "WALKED", |_| {});
        let zero = scene.session.document.layers.get("0").unwrap().handle;
        let space = scene.interaction_space_key_pub();
        scene.set_space_layer_walk(space, Some([zero].into_iter().collect()));
        scene.bump_geometry();
        scene.set_revealed(&[h[0]]);
        let filled: Vec<Handle> = scene
            .hatch_models_arc()
            .iter()
            .filter_map(|model| model.entity)
            .collect();
        assert!(
            filled.contains(&h[0]) && !filled.contains(&h[1]),
            "{filled:?}"
        );
        let pickable = scene.hatch_interaction_filter();
        assert!(pickable(h[0]));
        assert!(!pickable(h[1]));
    }

    #[test]
    fn an_object_snap_finds_a_revealed_member() {
        use crate::snap::{SnapType, Snapper};
        use glam::{DVec3, Mat4, Vec3};
        let (mut scene, h) = lines(1);
        on_layer(&mut scene, &h, "F", |l| l.flags.frozen = true);
        let snap = |scene: &Scene| {
            let mut snapper = Snapper::default();
            snapper.enabled.clear();
            snapper.enabled.insert(SnapType::Endpoint);
            snapper.snap3d_enabled = false;
            snapper.grid_snap_on = false;
            let scale = 0.02;
            let point = DVec3::new(10.0, 0.2, 0.0);
            let wires = scene.entity_wires();
            snapper
                .snap(
                    point,
                    iced::Point::new(
                        500.0 + point.x as f32 * 500.0 * scale,
                        500.0 - point.y as f32 * 500.0 * scale,
                    ),
                    &*wires,
                    Mat4::from_scale(Vec3::splat(scale)),
                    DVec3::ZERO,
                    iced::Rectangle {
                        x: 0.0,
                        y: 0.0,
                        width: 1000.0,
                        height: 1000.0,
                    },
                    Vec3::ZERO,
                    (Vec3::X, Vec3::Y, Vec3::Z),
                    None,
                )
                .map(|hit| hit.world)
        };
        assert!(snap(&scene).is_none());
        scene.set_revealed(&h);
        let hit = snap(&scene).expect("an endpoint snap");
        assert!(
            (hit - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-6,
            "{hit:?}"
        );
    }
}
