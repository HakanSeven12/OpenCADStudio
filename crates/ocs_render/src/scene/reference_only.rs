//! Reference-only designation (API v9): the set is
//! `ocs_session::reference_only`; its tests that draw through the scene stay here.

pub use ocs_session::reference_only::*;
#[cfg(test)]
use document::types::Handle;

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{EntityType, Line};

    fn handle(value: u64) -> Handle {
        Handle::new(value)
    }

    #[test]
    fn marking_and_unmarking_report_and_track_membership() {
        let mut designation = ReferenceOnlyDesignation::default();
        assert!(!designation.is_marked(handle(7)));
        assert!(designation.set(handle(7), true));
        assert!(designation.is_marked(handle(7)));
        // Idempotent: a second mark changes nothing and reports it — the
        // property that terminates re-mark loops.
        assert!(!designation.set(handle(7), true));
        assert!(designation.set(handle(7), false));
        assert!(!designation.is_marked(handle(7)));
        assert!(!designation.set(handle(7), false));
        assert!(designation.handles().is_empty());
    }

    #[test]
    fn removing_a_handle_forgets_it() {
        let mut designation = ReferenceOnlyDesignation::default();
        designation.set(handle(7), true);
        designation.remove(handle(7));
        assert!(!designation.is_marked(handle(7)));
        // Removing an unmarked handle is a no-op.
        designation.remove(handle(8));
        assert!(designation.is_empty());
    }

    #[test]
    fn retain_present_drops_entries_of_absent_entities() {
        let mut document = document::Document::new();
        let live = document.add_entity(EntityType::Line(Line::new())).unwrap();
        let mut designation = ReferenceOnlyDesignation::default();
        designation.set(live, true);
        designation.set(handle(999_999), true);
        designation.retain_present(&document);
        assert!(designation.is_marked(live));
        assert!(!designation.is_marked(handle(999_999)));
    }

    #[test]
    fn scene_membership_is_guarded_by_entity_presence() {
        let mut scene = crate::scene::Scene::new();
        let handle = scene
            .session.document
            .add_entity(EntityType::Line(Line::new()))
            .unwrap();
        assert!(!scene.session.is_reference_only(handle));
        assert!(scene.session.set_reference_only_membership(handle, true));
        assert!(scene.session.is_reference_only(handle));
        // A stale set entry alone never designates: absent entities are not
        // reference-only even if the set still lists them.
        scene.session.set_reference_only_membership(Handle::new(999_999), true);
        assert!(!scene.session.is_reference_only(Handle::new(999_999)));
    }

    #[test]
    fn tessellated_wires_stamp_from_the_designation_set() {
        let document = document::Document::new();
        let line = EntityType::Line(Line::new());
        let handle = line.common().handle;
        let selected: rustc_hash::FxHashSet<Handle> = Default::default();
        let none: rustc_hash::FxHashSet<Handle> = Default::default();
        let mut designated: rustc_hash::FxHashSet<Handle> = Default::default();
        designated.insert(handle);
        let context = crate::scene::cache::block_cache::BlockCache::default();
        for designated in [&none, &designated] {
            let wires = crate::scene::tessellate_entity(
                &document,
                &selected,
                None,
                [0.0, 0.0, 0.0, 1.0],
                1.0,
                None,
                &line,
                Some(&context),
                None,
                None,
                None,
                designated,
            );
            assert!(!wires.is_empty());
            assert!(
                wires
                    .iter()
                    .all(|wire| wire.reference_only == designated.contains(&handle)),
                "every wire carries the set's stamp for its entity"
            );
        }
    }
}
