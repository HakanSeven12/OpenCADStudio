#[test]
fn resident_bounds_preserve_translated_leaves_and_large_coordinate_snaps() {
    let x = 6_517_637.156_6;
    let y = 6_568_363.349_7;
    let mut copy = crate::scene::model::instance_model::stub_wire(
        Arc::new(sample()),
        [-1., -1., 1., 1.],
        [x, y, 0.],
        0.,
    );
    copy.name = "21".into();
    let mut with_key = wire("22", vec![], [0., 0., 1., 1.]);
    with_key.key_vertices.push([x, y, 0.]);
    let mut unknown = WireModel::solid("23".into(), vec![[0., 0., 0.]], [1.; 4], false);
    unknown.aabb = WireModel::UNBOUNDED_AABB;
    let mut unbounded_copy = crate::scene::model::instance_model::stub_wire(
        Arc::new(vec![unknown]),
        WireModel::UNBOUNDED_AABB,
        [x, y, 0.],
        0.,
    );
    unbounded_copy.name = "24".into();
    let wires = Arc::new(vec![copy, with_key, unbounded_copy, marker("25")]);
    // The last wire stands for a synthesized marker outside the directory.
    let bounds: Vec<_> = wires[..3].iter().map(grip_snap_bounds).collect();
    for (u, v) in [(x, y), (x + 0.5, y + 0.5), (0., 0.), (100., 100.)] {
        let area = [u - 0.001, v - 0.001, u + 0.001, v + 0.001];
        let full = InteractionCandidates::all_near(Arc::clone(&wires), area).materialize_stubs();
        let fast = InteractionCandidates::near_with_slot_bounds(Arc::clone(&wires), area, &bounds).materialize_stubs();
        assert_eq!(names(&fast), names(&full));
    }
}

use super::*;
use iced::{Point, Rectangle};

fn wire(name: &str, pts: Vec<[f32; 3]>, aabb: [f32; 4]) -> WireModel {
    let mut w = WireModel::solid(name.to_string(), pts, [1.0; 4], false);
    w.aabb = aabb;
    w
}

fn sample() -> Vec<WireModel> {
    vec![
        wire(
            "5",
            vec![[-0.5, -0.5, 0.0], [0.5, 0.5, 0.0]],
            [-0.5, -0.5, 0.5, 0.5],
        ),
        wire(
            "9",
            vec![[0.1, -0.9, 0.0], [0.9, -0.1, 0.0]],
            [0.1, -0.9, 0.9, -0.1],
        ),
        wire(
            "13",
            vec![[-0.9, 0.2, 0.0], [-0.2, 0.9, 0.0]],
            [-0.9, 0.2, -0.2, 0.9],
        ),
    ]
}

#[test]
fn box_selection_keeps_noncontiguous_wires_of_the_same_entity() {
    let mut wires = sample();
    wires[2].name = wires[0].name.clone();
    let wires = Arc::new(wires);
    let index = InteractionIndex::build(&wires);

    let hit = index.query_xy_box_wires(Arc::clone(&wires), [-0.86, 0.23, -0.77, 0.33]);

    assert_eq!(hit.wire_indices, Some(vec![0, 2]));
    assert!(Arc::ptr_eq(&hit.snapshot_arc().unwrap(), &wires));
}

#[test]
fn area_query_matches_full_query_where_it_is_read() {
    let wires = sample();
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);
    let aabb = [-2.0, -2.0, 2.0, 2.0];

    let full = index.query_xy(Arc::clone(&arc), aabb);
    let area = index.query_xy_area(Arc::clone(&arc), aabb);

    fn normalise<T: Copy + Ord>(v: &Option<Vec<T>>) -> Option<Vec<T>> {
        v.as_ref().map(|items| {
            let mut items = items.clone();
            items.sort_unstable();
            items.dedup();
            items
        })
    }
    assert_eq!(area.wire_indices, full.wire_indices);
    assert_eq!(normalise(&area.segments), normalise(&full.segments));
    assert_eq!(
        normalise(&area.fill_triangles),
        normalise(&full.fill_triangles),
    );
    assert_eq!(
        normalise(&area.pick_triangles),
        normalise(&full.pick_triangles),
    );
    assert_eq!(normalise(&area.glyphs), normalise(&full.glyphs));
    assert_eq!(area.query_aabb, full.query_aabb);

    // The sample carries no hatches or text, so the equality above is
    // thin for those three. What matters is that they stay indexed at all:
    // dropping one to `None` is what would silently unselect a hatch.
    assert!(area.fill_triangles.is_some());
    assert!(area.pick_triangles.is_some());
    assert!(area.glyphs.is_some());

    assert!(area.snap_points.is_none());
    assert!(area.key_vertices.is_none());
    assert!(area.key_segments.is_none());
    assert!(full.snap_points.is_some(), "the full query still snaps");
}

#[test]
fn snap_screen_query_omits_unrelated_viewport_sized_markers() {
    use crate::scene::model::wire_model::{PointMarker, SnapHint};

    let mut far = wire("5", vec![], [20.0, 20.0, 20.0, 20.0]);
    far.point_marker = Some(Box::new(PointMarker {
        origin: glam::DVec3::new(20.0, 20.0, 0.0),
        normal: glam::DVec3::Z,
        axis_x: glam::DVec3::X,
        axis_y: glam::DVec3::Y,
        viewport_percent: 5.0,
    }));
    far.snap_pts = vec![(glam::DVec3::new(20.0, 20.0, 0.0), SnapHint::Node)];

    let mut near = wire("9", vec![], [20.0, 20.0, 20.0, 20.0]);
    near.point_marker = Some(Box::new(PointMarker {
        origin: glam::DVec3::ZERO,
        normal: glam::DVec3::Z,
        axis_x: glam::DVec3::X,
        axis_y: glam::DVec3::Y,
        viewport_percent: 5.0,
    }));
    near.snap_pts = vec![(glam::DVec3::ZERO, SnapHint::Node)];

    let wires = Arc::new(vec![far, near]);
    let index = InteractionIndex::build(&wires);
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let screen_rect = [98.0, 98.0, 102.0, 102.0];
    assert!(index.snap_points.xy.get().is_none());
    assert!(index.key_vertices.xy.get().is_none());
    assert!(index.key_segments.xy.get().is_none());
    #[cfg(not(target_arch = "wasm32"))]
    {
        index.prepare_screen();
        assert!(index.screen_ready());
    }
    let full = index.query_pick_screen(
        Arc::clone(&wires),
        screen_rect,
        glam::Mat4::IDENTITY,
        glam::DVec3::ZERO,
        bounds,
    );
    assert!(full.snap_points().is_none());
    assert!(!index.snap_points.screen_ready());
    assert!(!index.key_vertices.screen_ready());
    assert!(!index.key_segments.screen_ready());
    let snap = index.query_snap_screen_with_category(
        Arc::clone(&wires),
        screen_rect,
        glam::Mat4::IDENTITY,
        glam::DVec3::ZERO,
        bounds,
        SnapQueryCategory::Full,
    );

    assert_eq!(full.len(), 2, "the general pick query includes markers");
    assert_eq!(snap.len(), 1, "OSNAP includes only the nearby node");
    assert!(index.snap_points.screen_ready());
    assert!(index.snap_points.xy.get().is_none());
    assert_eq!(
        index.snap_points.query_xy([-1.0, -1.0, 1.0, 1.0]),
        vec![SnapPointRef { wire: 1, index: 0 }],
    );
    assert!(index.snap_points.xy.get().is_some());
    assert_eq!(
        snap.snap_points(),
        Some(&[SnapPointRef { wire: 1, index: 0 }][..])
    );
    assert_eq!(
        snap.source_wire(1).map(|wire| wire.name.as_str()),
        Some("9")
    );

    let parts = || {
        index.snap_candidate_parts_screen(
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
            SnapQueryCategory::Full,
        )
    };
    assert_eq!(index.snap_candidate_keys(&parts()), vec![(9, 0)]);
    let local_wires = Arc::new(vec![wires[1].clone()]);
    let mut local_runs = SharedWireRuns::default();
    local_runs.push(&local_wires, 0);
    let slots = rustc_hash::FxHashMap::from_iter([((9, 0), 0)]);
    let remapped = index.query_remapped_snap_screen_from_parts_with_category(
        Arc::new(local_runs),
        &slots,
        parts(),
        screen_rect,
        crate::scene::pick::hit_test::PaneView { bounds, view_rot: glam::Mat4::IDENTITY, eye: glam::DVec3::ZERO },
        SnapQueryCategory::Full,
    );
    assert_eq!(remapped.len(), 1);
    assert_eq!(
        remapped.snap_points(),
        Some(&[SnapPointRef { wire: 0, index: 0 }][..])
    );
    assert_eq!(
        remapped.source_wire(0).map(|wire| wire.name.as_str()),
        Some("9")
    );
}

#[test]
fn discrete_preview_query_keeps_snap_features_without_general_segments() {
    use crate::scene::model::wire_model::SnapHint;

    let mut line = wire(
        "21",
        vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        [-1.0, 0.0, 1.0, 0.0],
    );
    line.snap_pts = vec![(glam::DVec3::ZERO, SnapHint::Node)];
    line.key_vertices = vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let wires = Arc::new(vec![line]);
    let index = InteractionIndex::build(&wires);
    let aabb = [-0.1, -0.1, 0.1, 0.1];

    let full_xy =
        index.query_snap_xy_with_category(Arc::clone(&wires), aabb, SnapQueryCategory::Full);
    let preview_xy = index.query_snap_xy_with_category(
        Arc::clone(&wires),
        aabb,
        SnapQueryCategory::DiscretePreview,
    );
    assert_eq!(preview_xy.len(), full_xy.len());
    assert_eq!(preview_xy.snap_points(), full_xy.snap_points());
    assert_eq!(preview_xy.key_vertices(), full_xy.key_vertices());
    assert_eq!(preview_xy.key_segments(), full_xy.key_segments());
    assert_eq!(preview_xy.segments(), Some(&[][..]));
    assert!(full_xy.segments().is_some_and(|items| !items.is_empty()));

    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let screen_rect = [99.0, 99.0, 101.0, 101.0];
    let full_screen = index.query_snap_screen_with_category(
        Arc::clone(&wires),
        screen_rect,
        glam::Mat4::IDENTITY,
        glam::DVec3::ZERO,
        bounds,
        SnapQueryCategory::Full,
    );
    let preview_screen = index.query_snap_screen_with_category(
        wires,
        screen_rect,
        glam::Mat4::IDENTITY,
        glam::DVec3::ZERO,
        bounds,
        SnapQueryCategory::DiscretePreview,
    );
    assert_eq!(preview_screen.len(), full_screen.len());
    assert_eq!(preview_screen.snap_points(), full_screen.snap_points());
    assert_eq!(preview_screen.key_vertices(), full_screen.key_vertices());
    assert_eq!(preview_screen.key_segments(), full_screen.key_segments());
    assert_eq!(preview_screen.segments(), Some(&[][..]));
    assert!(full_screen
        .segments()
        .is_some_and(|items| !items.is_empty()));
}

#[test]
fn discrete_preview_uses_feature_sources_without_general_wire_candidates() {
    let mut indexed_endpoint = wire(
        "indexed-endpoint",
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        WireModel::UNBOUNDED_AABB,
    );
    indexed_endpoint.key_vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let unindexed_wire = wire(
        "unindexed",
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        WireModel::UNBOUNDED_AABB,
    );
    let broad_finite_wire = wire(
        "broad-finite",
        vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        [-1.0, -1.0, 1.0, 1.0],
    );
    let wires = Arc::new(vec![indexed_endpoint, unindexed_wire, broad_finite_wire]);
    let index = InteractionIndex::build(&wires);
    let aabb = [-0.1, -0.1, 0.1, 0.1];

    let preview = index.query_snap_xy_with_category(
        Arc::clone(&wires),
        aabb,
        SnapQueryCategory::DiscretePreview,
    );
    assert_eq!(preview.len(), 1);
    assert_eq!(preview.key_vertices().unwrap().len(), 1);
    assert_eq!(preview.source_wire(0).unwrap().name, "indexed-endpoint");

    let full = index.query_snap_xy_with_category(wires, aabb, SnapQueryCategory::Full);
    assert_eq!(full.len(), 3);
}

#[test]
fn remapped_discrete_preview_does_not_restore_unbounded_wire_candidates() {
    let mut endpoint = wire(
        "21",
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        WireModel::UNBOUNDED_AABB,
    );
    endpoint.key_vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let unrelated = wire(
        "22",
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        WireModel::UNBOUNDED_AABB,
    );
    let base_wires = Arc::new(vec![endpoint.clone(), unrelated.clone()]);
    let local_wires = Arc::new(vec![endpoint, unrelated]);
    let local_runs = || {
        let mut runs = SharedWireRuns::default();
        runs.push(&local_wires, 0);
        runs.push(&local_wires, 1);
        Arc::new(runs)
    };
    let slots = rustc_hash::FxHashMap::from_iter([((21, 0), 0), ((22, 0), 1)]);
    let index = InteractionIndex::build(&base_wires);
    let aabb = [-0.1, -0.1, 0.1, 0.1];

    let remapped = |wires: Arc<SharedWireRuns>, category| {
        index.query_remapped_snap_xy_from_parts_with_category(
            wires,
            &slots,
            index.snap_candidate_parts_xy(aabb, category),
            aabb,
            category,
        )
    };
    let preview_parts = index.snap_candidate_parts_xy(aabb, SnapQueryCategory::DiscretePreview);
    assert_eq!(index.snap_candidate_keys(&preview_parts), vec![(21, 0)]);
    let preview = remapped(local_runs(), SnapQueryCategory::DiscretePreview);
    assert_eq!(preview.len(), 1);
    assert_eq!(preview.source_wire(0).unwrap().name, "21");

    let full = remapped(local_runs(), SnapQueryCategory::Full);
    assert_eq!(full.len(), 2, "full snap still includes unbounded wires");
}

#[test]
fn projected_snap_materializes_only_aperture_children_of_large_nested_block() {
    use crate::scene::model::instance_model::stub_wire;
    let children = (0..1_000).map(|i| {
        let x = i as f32 * 2.0;
        wire("1", vec![[x, 0.0, 0.0], [x + 0.1, 0.1, 0.0]], [x, 0.0, x + 0.1, 0.1])
    }).collect::<Vec<_>>();
    let inner = stub_wire(Arc::new(children), [0.0, 0.0, 1998.1, 0.1], [0.0; 3], 0.0);
    let mut root = stub_wire(Arc::new(vec![inner]), [0.0, 0.0, 1998.1, 0.1], [10.0, 0.0, 0.0], 0.0);
    root.name = "42".into();
    let wires = Arc::new(vec![root]);
    let index = InteractionIndex::build(&wires);
    let bounds = Rectangle { x: 0.0, y: 0.0, width: 200.0, height: 200.0 };
    let query = || index.query_snap_screen_with_category(
        Arc::clone(&wires), [95.0, 85.0, 115.0, 105.0],
        Mat4::IDENTITY, DVec3::new(10.0, 0.0, 0.0), bounds,
        SnapQueryCategory::Full,
    );
    assert_eq!(query().len(), 1);
    let full = query().materialize_stubs();
    let local = query().materialize_screen_snap_stubs();
    assert_eq!(full.len(), 1_000);
    assert_eq!(local.len(), 1);
    assert_eq!(local.get(0).unwrap().name, "42");
    assert_eq!(local.get(0).unwrap().points[0], full.get(0).unwrap().points[0]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn projected_snap_prewarm_builds_all_feature_trees() {
    let index = InteractionIndex::build(&sample());
    assert!(!index.snap_screen_ready());
    index.prepare_screen();
    assert!(!index.snap_screen_ready());
    index.prepare_snap_screen();
    assert!(index.snap_screen_ready());
}

#[test]
fn discrete_preview_finds_features_inside_a_nearby_instance_stub() {
    let mut leaf = wire("1", vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]], [1.0, 1.0, 2.0, 1.0]);
    leaf.key_vertices = vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]];
    let mut stub = crate::scene::model::instance_model::stub_wire(
        Arc::new(vec![leaf]), [1.0, 1.0, 2.0, 1.0], [10.0, 0.0, 0.0], 0.0,
    );
    stub.name = "23".into();
    let wires = Arc::new(vec![stub]);
    let index = InteractionIndex::build(&wires);
    let near = [10.9, 0.9, 11.1, 1.1];
    let parts = index.snap_candidate_parts_xy(near, SnapQueryCategory::DiscretePreview);
    assert_eq!(index.snap_candidate_keys(&parts), vec![(23, 0)]);
    let candidates = index.query_snap_xy_with_category(wires, near, SnapQueryCategory::DiscretePreview)
        .materialize_stubs();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates.source_wire(0).unwrap().key_vertices[0], [11.0, 1.0, 0.0]);
    let far = index.snap_candidate_parts_xy([0.0, 0.0, 0.1, 0.1], SnapQueryCategory::DiscretePreview);
    assert!(index.snap_candidate_keys(&far).is_empty());
}

#[test]
fn the_area_merge_dedups_wire_indices_and_nothing_else() {
    let arc = Arc::new(sample());
    let base = |indices: Vec<u32>, segments: Vec<SegmentRef>| InteractionCandidates {
        wires: CandidateWires::Snapshot(Arc::clone(&arc)),
        wire_indices: Some(indices),
        segments: Some(segments),
        snap_points: None,
        key_vertices: None,
        key_segments: None,
        fill_triangles: Some(Vec::new()),
        pick_triangles: Some(Vec::new()),
        glyphs: Some(Vec::new()),
        query_aabb: Some([-2.0, -2.0, 2.0, 2.0]),
        screen_rect: None,
        screen_view: None,
        whole: false,
    };
    let seg = |wire: u32| SegmentRef { wire, start: 0 };

    let mut merged = base(vec![2, 0], vec![seg(2), seg(0)]);
    merged.extend_indexed_area(base(vec![1, 0], vec![seg(1), seg(0)]));

    assert_eq!(merged.wire_indices, Some(vec![0, 1, 2]));
    assert_eq!(
        merged.segments,
        Some(vec![seg(2), seg(0), seg(1), seg(0)]),
        "the other categories are appended as they come",
    );
}

/// `Scene::materialize_stubs_cached` serves a repeated unrestricted query
/// by handing a stored expansion to `with_materialized` instead of
/// expanding again. That substitution is only sound if it produces the
/// same candidates `materialize_stubs` would have, and if the two guards
/// it relies on hold: the query is unrestricted, and the source is a
/// plain snapshot whose identity can be compared.
#[test]
fn a_stored_expansion_stands_in_for_re_expanding_the_same_wires() {
    // Three leaves, so expanding the one stub genuinely grows the set —
    // a single-leaf prototype expands one-for-one and would let the
    // "did it expand at all" check below pass on nothing.
    let proto: Vec<WireModel> = (0..3)
        .map(|i| {
            let f = i as f32;
            wire(
                &format!("leaf{i}"),
                vec![[f, f, 0.0], [f + 1.0, f + 1.0, 0.0]],
                [f, f, f + 1.0, f + 1.0],
            )
        })
        .collect();
    let stub = crate::scene::model::instance_model::stub_wire(
        Arc::new(proto),
        [0.0, 0.0, 4.0, 4.0],
        [10.0, 20.0, 0.0],
        1.0,
    );
    let mut wires = sample();
    wires.push(stub);
    let arc = Arc::new(wires);

    let fresh = InteractionCandidates::all(Arc::clone(&arc));
    assert!(
        fresh.expansion_is_unrestricted(),
        "a whole-set query is what the cache is allowed to reuse"
    );
    assert!(
        fresh.has_stubs(),
        "the fixture must have something to expand"
    );
    assert!(
        fresh.snapshot_arc().is_some_and(|a| Arc::ptr_eq(&a, &arc)),
        "the source identity is what the cache keys on"
    );

    let expanded = InteractionCandidates::all(Arc::clone(&arc)).materialize_stubs();
    let stored = expanded
        .snapshot_arc()
        .expect("an expansion is a plain snapshot");

    // The cache's path: same source, expansion handed over rather than redone.
    let reused = InteractionCandidates::all(Arc::clone(&arc)).with_materialized(stored);

    let names = |c: &InteractionCandidates| {
        let mut n: Vec<String> = c.iter().map(|w| w.name.to_string()).collect();
        n.sort();
        n
    };
    assert_eq!(names(&reused), names(&expanded));
    assert_eq!(reused.len(), expanded.len());
    assert!(
        expanded.len() > arc.len(),
        "the stub must actually have added a copy, or this proves nothing"
    );
}

#[test]
fn a_local_expansion_keeps_every_leaf_the_aperture_could_hit() {
    // Leaves 100 units apart, so a few-unit aperture excludes most of
    // them and the restriction has something to skip.
    let proto: Vec<WireModel> = [0.0f32, 100.0, 200.0]
        .iter()
        .enumerate()
        .map(|(i, &o)| {
            wire(
                &format!("leaf{i}"),
                vec![[o, o, 0.0], [o + 1.0, o + 1.0, 0.0]],
                [o, o, o + 1.0, o + 1.0],
            )
        })
        .collect();
    let stub = crate::scene::model::instance_model::stub_wire(
        Arc::new(proto),
        [0.0, 0.0, 201.0, 201.0],
        [0.0, 0.0, 0.0],
        0.0,
    );
    let mut wires = sample();
    wires.push(stub);
    let arc = Arc::new(wires);

    let aperture = [-5.0, -5.0, 5.0, 5.0];
    assert!(
        !InteractionCandidates::all_near(Arc::clone(&arc), aperture)
            .expansion_is_unrestricted(),
        "a region-bearing fallback must never be stored as a whole-set expansion"
    );

    let full = InteractionCandidates::all(Arc::clone(&arc)).materialize_stubs();
    let local = InteractionCandidates::all_near(Arc::clone(&arc), aperture).materialize_stubs();

    // Everything the aperture could actually hit, from either expansion.
    let reachable = |c: &InteractionCandidates| {
        let mut names: Vec<String> = c
            .iter()
            .filter(|w| {
                let [x0, y0, x1, y1] = w.aabb.map(f64::from);
                !(x1 < aperture[0] || x0 > aperture[2] || y1 < aperture[1] || y0 > aperture[3])
            })
            .map(|w| w.name.to_string())
            .collect();
        names.sort();
        names
    };

    assert_eq!(
        reachable(&local),
        reachable(&full),
        "restricting the expansion must not cost a candidate the caller could hit"
    );
    assert!(
        local.iter().count() < full.iter().count(),
        "the far leaves must actually have been skipped, or this proves nothing"
    );
}

/// A wire that only snaps and has no finite box, as an insert's marker.
fn marker(name: &str) -> WireModel {
    use crate::scene::model::wire_model::SnapHint;
    let mut marker = WireModel::solid(name.to_string(), Vec::new(), [1.0; 4], false);
    marker.snap_pts = vec![(DVec3::ZERO, SnapHint::Insertion)];
    marker
}

/// The two blank slots the resident set leaves: a hidden entity's, with
/// an empty box and no name, and the rest of a run that got shorter,
/// under its entity's name with the default unbounded box.
fn blank_slots() -> [WireModel; 2] {
    let mut hidden = WireModel::solid(String::new(), Vec::new(), [0.0; 4], false);
    hidden.aabb = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let spare = WireModel::solid("5".to_string(), Vec::new(), [0.0; 4], false);
    [hidden, spare]
}

fn names(candidates: &InteractionCandidates) -> Vec<String> {
    let mut names: Vec<String> = candidates.iter().map(|w| w.name.to_string()).collect();
    names.sort();
    names
}

/// The resident set leaves blank slots behind: where an entity is hidden
/// (an empty box) and where a run got shorter (the default unbounded
/// box). They hold nothing to pick or snap, so no query lists them. A
/// wire with no box that holds what cannot be measured, a block copy
/// here, still reaches every query.
#[test]
fn blank_slots_are_not_candidates() {
    let mut copy = crate::scene::model::instance_model::stub_wire(
        Arc::new(sample()),
        WireModel::UNBOUNDED_AABB,
        [0.0, 0.0, 0.0],
        0.0,
    );
    copy.name = "21".to_string().into();
    let mut wires = sample();
    wires.extend(blank_slots());
    wires.push(copy);
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);

    let away = index.query_xy(Arc::clone(&arc), [50.0, 50.0, 51.0, 51.0]);
    assert_eq!(
        names(&away),
        ["21"],
        "away from every object only the block copy is listed, not the blank slots"
    );
    let on_five = index.query_xy(Arc::clone(&arc), [-0.45, -0.45, -0.3, 0.1]);
    assert_eq!(names(&on_five), ["21", "5"]);
}

/// A wire with no stored box is measured by what it carries. An insert's
/// marker carries its insertion snap alone, so it is a candidate near
/// that point and not in every query of the drawing, indexed or not.
#[test]
fn a_wire_that_only_snaps_is_a_candidate_near_its_snap_point() {
    let mut copy = crate::scene::model::instance_model::stub_wire(
        Arc::new(sample()),
        [0.0, 0.0, 1.0, 1.0],
        [200.0, 200.0, 0.0],
        0.0,
    );
    copy.name = "30".to_string().into();
    let mut wires = sample();
    wires.extend([marker("21"), copy]);
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);

    let away = [50.0, 50.0, 51.0, 51.0];
    let at_the_snap = [-0.05, -0.05, 0.05, 0.05];
    assert_eq!(
        names(&index.query_xy(Arc::clone(&arc), away)),
        [""; 0],
        "the marker's snap point is at the origin, 50 units away"
    );
    assert_eq!(
        names(&index.query_xy(Arc::clone(&arc), at_the_snap)),
        ["21", "5"]
    );
    // With no index yet, the fallback copies the same wires.
    let unindexed = |query| {
        names(&InteractionCandidates::all_near(Arc::clone(&arc), query).materialize_stubs())
    };
    assert_eq!(unindexed(away), [""; 0]);
    assert_eq!(unindexed(at_the_snap), ["21", "5"]);
}

/// With no index yet, the fallback copies the wires the caller is about
/// to hit-test. A plain wire whose box misses the query is left out, as
/// a block copy's leaf is: it could not be hit there. So is a blank
/// slot. A far wire with a snap point in the query stays.
#[test]
fn a_local_expansion_leaves_out_plain_wires_away_from_the_aperture() {
    let proto = vec![wire(
        "leaf",
        vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        [0.0, 0.0, 1.0, 1.0],
    )];
    let mut stub = crate::scene::model::instance_model::stub_wire(
        Arc::new(proto),
        [0.0, 0.0, 1.0, 1.0],
        [0.0, 0.0, 0.0],
        0.0,
    );
    stub.name = "30".to_string().into();
    let far = wire(
        "40",
        vec![[300.0, 300.0, 0.0], [301.0, 301.0, 0.0]],
        [300.0, 300.0, 301.0, 301.0],
    );
    let mut wires = sample();
    // An arc 300 units away whose centre, a snap point, is at the origin.
    let mut arc_far = wire(
        "50",
        vec![[300.0, -1.0, 0.0], [300.0, 1.0, 0.0]],
        [300.0, -1.0, 300.0, 1.0],
    );
    arc_far.snap_pts = vec![(
        DVec3::ZERO,
        crate::scene::model::wire_model::SnapHint::Center,
    )];
    wires.extend([stub, far, arc_far, marker("21")]);
    wires.extend(blank_slots());
    let arc = Arc::new(wires);

    let aperture = [-5.0, -5.0, 5.0, 5.0];
    let local = InteractionCandidates::all_near(Arc::clone(&arc), aperture).materialize_stubs();
    let bounds: Vec<_> = arc.iter().map(grip_snap_bounds).collect();
    let fast = InteractionCandidates::near_with_slot_bounds(Arc::clone(&arc), aperture, &bounds)
        .materialize_stubs();
    assert_eq!(names(&fast), names(&local));
    assert_eq!(
        names(&local),
        ["13", "21", "30", "5", "50", "9"],
        "the wires near the aperture, the block copy (30), the marker and \
         the arc centred there; not the plain wire 300 units away, nor \
         the blank slots"
    );
}

/// An index-restricted result depends on the query, not just the wires, so
/// it must never be served from the whole-set cache.
#[test]
fn a_restricted_query_is_not_offered_to_the_expansion_cache() {
    let wires = sample();
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);
    let restricted = index.query_xy(Arc::clone(&arc), [-2.0, -2.0, 2.0, 2.0]);
    assert!(
        !restricted.expansion_is_unrestricted(),
        "a query-limited candidate set must bypass the cache"
    );
}

// World (x,y) → screen ((x+1)*100, (1-y)*100) over a 200×200 viewport, the
// same identity ortho view the hit-test tests use.
#[test]
fn box_selection_picks_the_same_handles_from_either_query() {
    let wires = sample();
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);
    let aabb = [-2.0, -2.0, 2.0, 2.0];
    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let eye = glam::DVec3::ZERO;

    for crossing in [false, true] {
        let full = index.query_xy(Arc::clone(&arc), aabb);
        let area = index.query_xy_area(Arc::clone(&arc), aabb);
        let hit = |c: &InteractionCandidates| {
            let mut names = crate::scene::pick::hit_test::box_hit(
                Point::new(0.0, 0.0),
                Point::new(200.0, 200.0),
                crossing,
                c,
                glam::Mat4::IDENTITY,
                eye,
                bounds,
            )
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();
            names.sort();
            names
        };
        let from_full = hit(&full);
        assert!(!from_full.is_empty(), "the box covers the whole sample");
        assert_eq!(hit(&area), from_full, "crossing={crossing}");
    }
}
