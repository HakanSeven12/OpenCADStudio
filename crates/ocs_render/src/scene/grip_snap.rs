//! Keep a bounded, local expansion of nested inserts for one grip drag.
use super::{InteractionCandidates, PointArea, Scene, SnapQueryCategory, WireModel, WireSet};
use glam::{DVec3, Mat4};
use iced::Rectangle;
use std::sync::{Arc, Weak};

/// The weak reference guards against address reuse without retaining a
/// drawing or making the resident geometry immutable during a drag.
pub struct GripSnapCache {
    source: Weak<Vec<WireModel>>,
    epoch: u64,
    area: [f64; 4],
    // A dense window remembers the miss instead of retrying on each event.
    expanded: Option<Arc<Vec<WireModel>>>,
}

impl GripSnapCache {
    fn covers(&self, source: &Arc<Vec<WireModel>>, epoch: u64, query: [f64; 4]) -> bool {
        self.epoch == epoch
            && self.source.as_ptr() == Arc::as_ptr(source)
            && self.area[0] <= query[0]
            && self.area[1] <= query[1]
            && self.area[2] >= query[2]
            && self.area[3] >= query[3]
    }
}

impl Scene {
    /// Reuse only the expanded geometry. Recompute the exact aperture,
    /// visibility exclusions and both snap passes for every pointer event.
    #[allow(clippy::too_many_arguments)]
    pub fn grip_snap_candidates_near(
        &self,
        cache: &mut Option<Box<GripSnapCache>>,
        source: WireSet,
        cursor: DVec3,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        radius_px: f32,
    ) -> InteractionCandidates {
        let scale = |v: glam::Vec4| (v.x * bounds.width * 0.5).hypot(v.y * bounds.height * 0.5);
        let scale = scale(view_rot.x_axis).min(scale(view_rot.y_axis));
        if source.wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
            && view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6
            && scale.is_finite()
            && scale > 1e-6
            && cursor.is_finite()
            && self.interaction_source_is_resident(&source.wires, bounds.height)
        {
            let area_at = |pixels: f32| {
                let r = pixels.max(0.0) as f64 / scale as f64;
                [cursor.x - r, cursor.y - r, cursor.x + r, cursor.y + r]
            };
            // A short run of cursor movements usually stays within this margin.
            let margin = (radius_px * 12.0).clamp(0.0, 256.0);
            let candidates = self.resident_grip_snap_xy(
                cache,
                source.wires,
                area_at(radius_px),
                area_at(radius_px + margin),
            );
            // Only expanded inserts are cached. Query the point table at
            // the current cursor position, just like an ordinary snap.
            if !source.points.is_empty() {
                if let Some(area) = PointArea::around(cursor, radius_px, view_rot, eye, bounds) {
                    return candidates.with_points(source.points.wires_near(&area, true));
                }
            }
            return candidates;
        }
        *cache = None;
        self.interaction_candidates_near(source, cursor, view_rot, eye, bounds, radius_px)
    }

    fn resident_grip_snap_xy(
        &self,
        cache: &mut Option<Box<GripSnapCache>>,
        wires: Arc<Vec<WireModel>>,
        query: [f64; 4],
        area: [f64; 4],
    ) -> InteractionCandidates {
        let epoch = self.epochs.geometry_epoch;
        if let Some(local) = cache.as_ref().filter(|c| c.covers(&wires, epoch, query)) {
            if let Some(expanded) = &local.expanded {
                return InteractionCandidates::from_grip_neighbourhood(Arc::clone(expanded), query);
            }
            return self.indexed_interaction_candidates_xy(
                wires,
                query,
                false,
                false,
                false,
                Some(SnapQueryCategory::Full),
            );
        }
        *cache = None;
        let exact = self.indexed_interaction_candidates_xy_stubbed(
            Arc::clone(&wires),
            query,
            false,
            false,
            false,
            Some(SnapQueryCategory::Full),
        );
        // A ready primitive index already handles narrow queries efficiently.
        if exact.segments().is_some() || !exact.has_stubs() {
            return self.materialize_stubs_cached(exact);
        }
        let expanded = self
            .unindexed_interaction_candidates(
                Arc::clone(&wires),
                false,
                Some(SnapQueryCategory::Full),
                Some(area),
            )
            .materialize_stubs();
        let fits = expanded.len() <= Self::INTERACTION_INDEX_MIN_WIRES
            && expanded
                .iter()
                .map(WireModel::estimated_resident_bytes)
                .sum::<usize>()
                <= 32 << 20;
        let local = cache.insert(Box::new(GripSnapCache {
            source: Arc::downgrade(&wires),
            epoch,
            area,
            expanded: fits.then(|| Arc::new(expanded.iter().cloned().collect())),
        }));
        match &local.expanded {
            Some(wires) => InteractionCandidates::from_grip_neighbourhood(Arc::clone(wires), query),
            None => self.materialize_stubs_cached(exact),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::model::instance_model::stub_wire;

    fn segment(name: &str, x: f32) -> WireModel {
        let mut wire = WireModel::solid(
            name.to_owned(),
            vec![[x, -0.5, 0.0], [x, 0.5, 0.0]],
            [1.0; 4],
            false,
        );
        wire.aabb = [x, -0.5, x, 0.5];
        wire
    }

    #[test]
    fn grip_snap_follows_the_cursor_across_points_stored_as_rows() {
        use document::entities::{Line, Point};
        use document::types::Vector3;
        use document::EntityType;

        let mut scene = Scene::new();
        scene.add_entities(
            (0..Scene::INTERACTION_INDEX_MIN_WIRES)
                .map(|n| {
                    let y = 10.0 + n as f64;
                    EntityType::Line(Line::from_coords(0.0, y, 0.0, 1.0, y, 0.0))
                })
                .collect(),
        );
        let handles = [0.0, 0.5].map(|x| {
            let mut point = Point::new();
            point.location = Vector3::new(x, 0.0, 0.0);
            scene.add_entity(EntityType::Point(point))
        });
        let source = scene.whole_hit_test_wires();
        assert!(source.wires.len() >= Scene::INTERACTION_INDEX_MIN_WIRES);
        assert_eq!(source.points.len(), 2);
        let mut cache = None;
        for (x, expected) in [0.0, 0.5].into_iter().zip(handles) {
            let hits = scene.grip_snap_candidates_near(
                &mut cache,
                source.clone(),
                DVec3::new(x, 0.0, 0.0),
                Mat4::IDENTITY,
                DVec3::ZERO,
                Rectangle::with_size(iced::Size::new(400.0, 300.0)),
                10.0,
            );
            // Before the wire index is ready the broad phase may return
            // ordinary lines too. The point table already filters its rows.
            let found_points: Vec<_> = hits
                .iter()
                .filter_map(|wire| Scene::handle_from_wire_name(&wire.name))
                .filter(|handle| source.points.contains(handle))
                .collect();
            assert_eq!(found_points, [expected]);
        }
    }

    #[test]
    fn grip_snap_reuses_the_region_but_requeries_the_aperture_and_preserves_snap_budgets() {
        let scene = Scene::new();
        let mut stub = stub_wire(
            Arc::new(vec![
                segment("1", 0.0),
                segment("2", 0.5),
                segment("3", 3.0),
            ]),
            [0.0, -0.5, 3.0, 0.5],
            [0.0; 3],
            0.0,
        );
        stub.name = "4".into();
        let mut source = vec![stub, segment("5", 0.0)];
        source.resize_with(Scene::INTERACTION_INDEX_MIN_WIRES, WireModel::default);
        let source = Arc::new(source);
        let mut cache = None;
        let mut query = |x: f64| {
            let mut drawing = scene.resident_grip_snap_xy(
                &mut cache,
                Arc::clone(&source),
                [x - 0.08, -0.08, x + 0.08, 0.08],
                [x - 1., -1., x + 1., 1.],
            );
            drawing.exclude_wires(|w| w.name.as_str() == "5");
            assert_eq!(drawing.len(), 1);
            // Indexed primitives would opt this unindexed drawing into a
            // different pairwise intersection solver during the drag.
            assert!(drawing.segments().is_none());
            assert_eq!(drawing.iter().next().unwrap().name.as_str(), "4");
            assert_eq!(drawing.iter().next().unwrap().point_world(0, 2.).x, x);
            drawing.snapshot_arc().unwrap()
        };
        let first = query(0.);
        assert!(Arc::ptr_eq(&first, &query(0.)));
        assert!(Arc::ptr_eq(&first, &query(0.5)));
        assert!(!Arc::ptr_eq(&first, &query(3.)));
        let cached = cache.unwrap();
        assert!(!cached.covers(&source, scene.epochs.geometry_epoch + 1, cached.area));
        let other = Arc::new(Vec::new());
        assert!(!cached.covers(&other, scene.epochs.geometry_epoch, cached.area));
    }
}
