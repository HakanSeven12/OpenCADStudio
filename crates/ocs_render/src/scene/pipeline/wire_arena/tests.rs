use super::*;
use crate::scene::view::camera::{Camera, Projection};

fn named(name: &str) -> WireModel {
    WireModel::solid_f64(
        name.to_string(),
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        [1.0; 4],
        false,
    )
}

fn ranges_of(names: &[&str]) -> Option<Vec<(Handle, usize, usize)>> {
    let wires: Vec<WireModel> = names.iter().map(|name| named(name)).collect();
    let refs: Vec<&WireModel> = wires.iter().collect();
    handle_ranges(&refs)
}

#[test]
fn chunked_slab_matches_rebased_patch_and_detects_a_changed_last_wire() {
    let line = named("42");
    let gap = WireModel::solid(
        "42".to_string(),
        vec![[0.0; 3], [f32::NAN; 3], [1.0; 3]],
        [1.0; 4],
        false,
    );
    let mut wires = vec![&line; WIRES_PER_CHUNK * 2 + 1];
    wires[WIRES_PER_CHUNK..2 * WIRES_PER_CHUNK].fill(&gap);
    let depth = crate::scene::slot_table::DrawDepthMap::from_iter([(42, [0.25, 0.125])]);
    let content = |offset, wires: &[&WireModel]| {
        let mut instances = Vec::new();
        let mut consts = Vec::new();
        let id = slab_content(wires.chunks(WIRES_PER_CHUNK).map(|part| {
            let start = offset + consts.len() as u32;
            append_chunk(part, &depth, false, start, &mut instances, &mut consts)
        }));
        assert_eq!(instances.len(), WIRES_PER_CHUNK + 1);
        assert_eq!(
            instances.last().unwrap().wire_id,
            offset + 2 * WIRES_PER_CHUNK as u32
        );
        assert_eq!(consts.len(), wires.len());
        id
    };
    let original = content(17, &wires);
    assert_eq!(original, content(0, &wires));
    let mut changed = named("42");
    changed.color[3] = 0.25;
    *wires.last_mut().unwrap() = &changed;
    assert_ne!(original, content(0, &wires));
}

/// A drawing with a geographic location has one marker wire with no
/// entity handle in its name. It must not stop the ranges of the others.
#[test]
fn a_marker_wire_gets_a_range_of_its_own() {
    let ranges = ranges_of(&["10", "10", "11", "geomarker-77"]).expect("ranges");
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0], (Handle::new(10), 0, 2));
    assert_eq!(ranges[1], (Handle::new(11), 2, 3));
    let (key, start, end) = ranges[2];
    assert_eq!((start, end), (3, 4));
    assert!(is_fixed_run_key(key), "the marker's key is not a handle");
    assert!(!is_fixed_run_key(Handle::new(10)));
    assert!(!is_fixed_run_key(Handle::new(77)));
}

/// Wires with no handle that follow each other are one run; runs that
/// an entity separates have different keys, so no slab replaces another.
#[test]
fn marker_runs_have_different_keys() {
    let ranges =
        ranges_of(&["geomarker-5", "camera-6", "camera-6", "20", "camera-7"]).expect("ranges");
    assert_eq!(ranges.len(), 3);
    assert_eq!((ranges[0].1, ranges[0].2), (0, 3));
    assert_eq!(ranges[1], (Handle::new(20), 3, 4));
    assert_eq!((ranges[2].1, ranges[2].2), (4, 5));
    assert_eq!(ranges[0].0, Handle::new(u64::MAX));
    assert_eq!(ranges[2].0, Handle::new(u64::MAX - 1));
}

/// The fixed-run keys are the top `FIXED_RUN_KEYS` values and no others.
#[test]
fn the_fixed_run_keys_are_only_the_top_of_the_range() {
    assert!(is_fixed_run_key(Handle::new(u64::MAX)));
    assert!(is_fixed_run_key(Handle::new(u64::MAX - FIXED_RUN_KEYS + 1)));
    assert!(!is_fixed_run_key(Handle::new(u64::MAX - FIXED_RUN_KEYS)));
    assert!(!is_fixed_run_key(Handle::new(1 << 40)));
    assert!(!is_fixed_run_key(Handle::new(0)));
}

#[test]
fn a_set_of_markers_only_and_an_empty_set_have_ranges() {
    assert_eq!(ranges_of(&[]).expect("ranges").len(), 0);
    let ranges = ranges_of(&["geomarker-1"]).expect("ranges");
    assert_eq!(ranges.len(), 1);
    assert_eq!((ranges[0].1, ranges[0].2), (0, 1));
}

/// The ranges of a set with no marker wire are as before.
#[test]
fn entity_wires_keep_their_handles_as_keys() {
    let ranges = ranges_of(&["3", "3", "4", "5", "5", "5"]).expect("ranges");
    assert_eq!(
        ranges,
        vec![
            (Handle::new(3), 0, 2),
            (Handle::new(4), 2, 3),
            (Handle::new(5), 3, 6)
        ]
    );
}

/// A handle in the range of the fixed-run keys could take a marker's
/// slab; such a set keeps the batched path, as an unnamed wire did before.
#[test]
fn a_handle_in_the_range_of_the_fixed_keys_gives_no_ranges() {
    let high = u64::MAX.to_string();
    assert!(ranges_of(&["10", "geomarker-1", &high]).is_none());
    assert!(ranges_of(&["10", &high]).is_some());
}

#[test]
fn wire_partition_excludes_blocks_and_preserves_mixed_run_edges() {
    let line = WireModel {
        name: "line".into(),
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0; 3], [1.0, 0.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let mesh = WireModel {
        name: "mesh".into(),
        fill_is_3d: true,
        ..line.clone()
    };
    let block = WireModel {
        render_instance: Some(Box::new(crate::scene::model::instance_model::RenderInstance {
            source_id: 1,
            translation: [0.0; 3],
        })),
        ..line.clone()
    };
    let block_mesh = WireModel {
        fill_is_3d: true,
        ..block.clone()
    };
    let hidden = WireModel {
        display_visible: false,
        ..line.clone()
    };
    let wires = [block, line, block_mesh, mesh, hidden, WireModel::default()];
    let (regular, edges) = split_wires(&wires);
    assert_eq!(
        regular.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
        ["line"]
    );
    assert_eq!(
        edges.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
        ["mesh"]
    );
}

fn slab() -> Slab {
    Slab {
        inst_off: 100,
        inst_len: 10,
        const_off: 20,
        const_len: 2,
        bounds: RunBounds {
            aabb: [0.0; 4],
            z: [0.0; 2],
        },
        base_depth: 0.0,
        content: 0,
        geometry: 0,
    }
}

fn room(inst_tail: u32) -> ArenaRoom {
    ArenaRoom { inst_tail, const_tail: 22, inst_cap: 1000, const_cap: 100 }
}

#[test]
fn terminal_slab_can_grow_without_relocating_the_arena() {
    assert!(can_resize_terminal_slab(
        &slab(),
        room(110),
        18,
        3,
        1,
    ));
}

#[test]
fn non_terminal_or_batched_resize_uses_clean_fallback() {
    assert!(!can_resize_terminal_slab(
        &slab(),
        room(111),
        18,
        3,
        1,
    ));
    assert!(!can_resize_terminal_slab(
        &slab(),
        room(110),
        18,
        3,
        2,
    ));
}

#[test]
fn packed_terminal_resize_obeys_order_and_capacity() {
    assert!(can_resize_packed_terminal_slab(&slab(), 110, 1000, 18, 1,));
    assert!(!can_resize_packed_terminal_slab(&slab(), 111, 1000, 18, 1,));
    assert!(!can_resize_packed_terminal_slab(&slab(), 110, 117, 18, 1,));
    assert!(!can_resize_packed_terminal_slab(&slab(), 110, 1000, 18, 2,));
}

#[test]
fn tombstones_use_the_shader_discard_sentinel() {
    assert!(blank_const().pattern_length < 0.0);
    assert!(blank_packed_instance().pattern_length < 0.0);
}

#[test]
fn partition_wires_partitions_preview_analytical_curves() {
    use crate::scene::model::wire_model::TangentGeom;
    let mut circle_preview = WireModel::default();
    circle_preview
        .tangent_geoms
        .push(TangentGeom::PlanarCircle {
            center: [1.0, 2.0, 3.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 10.0,
        });

    let mut arc_preview = WireModel::default();
    arc_preview.tangent_geoms.push(TangentGeom::Arc {
        center: [4.0, 5.0, 6.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 8.0,
        start_angle: 0.1,
        end_angle: 2.0,
    });

    let mut ellipse_preview = WireModel::default();
    ellipse_preview
        .tangent_geoms
        .push(TangentGeom::PlanarEllipse {
            center: [7.0, 8.0, 9.0],
            major_axis: [5.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            minor_axis_ratio: 0.6,
            start_param: 0.0,
            end_param: std::f64::consts::TAU,
        });

    let mut regular_line = WireModel::default();
    regular_line.points.push([0.0, 0.0, 0.0]);
    regular_line.points.push([1.0, 1.0, 1.0]);

    let wires = vec![circle_preview, arc_preview, ellipse_preview, regular_line];
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let partitioned = partition_wires(&wires, &depth_map);

    assert_eq!(partitioned.circle_instances.len(), 2);
    assert_eq!(partitioned.ellipse_instances.len(), 1);
    assert_eq!(partitioned.regular.len(), 1);
}

#[test]
fn stubbed_analytical_curve_keeps_its_draw_pipeline_and_owner() {
    use crate::display::instance_model::stub_wire;
    use crate::scene::model::wire_model::TangentGeom;

    let mut wire = WireModel::default();
    wire.set_depth_override(Some(0.25));
    wire.tangent_geoms.push(TangentGeom::PlanarCircle {
        center: [1_000_000.125, 2.0, 3.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 10.0,
    });
    let mut stub = stub_wire(
        std::sync::Arc::new(vec![wire]),
        [0.0, 0.0, 1.0, 1.0],
        [10.01, -20.0, -3.0],
        0.125,
    );
    stub.name = "42".to_owned().into();
    let depth_map = [(42, [0.5, 0.25])].into_iter().collect();
    let wires = [stub];
    let partitioned = partition_wires(&wires, &depth_map);
    assert!(partitioned.regular.is_empty());
    assert!(partitioned.instanced.is_empty());
    assert_eq!(partitioned.circle_owners, [Handle::new(42)]);
    let [circle] = partitioned.circle_instances.as_slice() else {
        panic!("expected one analytical circle");
    };
    let x = f64::from(circle.center_high[0]) + f64::from(circle.center_low[0]);
    assert!((x - 1_000_010.135).abs() < 1e-8);
    assert_eq!(circle.center_high[1..], [-18.0, 0.0]);
    assert_eq!(circle.params[2], 0.59375);
}

#[test]
fn patterned_circle_and_arc_stay_in_regular_wire_pipeline() {
    use crate::scene::model::wire_model::TangentGeom;

    let mut circle = WireModel {
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: vec![[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [-10.0, 0.0, 0.0]].into(),
            ..Default::default()
        }),
        ..WireModel::default()
    };
    circle.tangent_geoms.push(TangentGeom::PlanarCircle {
        center: [0.0, 0.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 10.0,
    });
    circle.set_dash_pattern(1.0, [0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    let mut arc = WireModel {
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: vec![[10.0, 0.0, 0.0], [7.0, 7.0, 0.0], [0.0, 10.0, 0.0]].into(),
            ..Default::default()
        }),
        ..WireModel::default()
    };
    arc.tangent_geoms.push(TangentGeom::Arc {
        center: [0.0, 0.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 10.0,
        start_angle: 0.0,
        end_angle: std::f64::consts::FRAC_PI_2,
    });
    arc.set_dash_pattern(1.0, [0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    let wires = vec![circle, arc];
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let partitioned = partition_wires(&wires, &depth_map);

    assert_eq!(
        partitioned.circle_instances.len(),
        0,
        "patterned circular curves must not use the analytical circle path"
    );
    assert_eq!(
        partitioned.regular.len(),
        2,
        "patterned circle and arc must fall back to the regular dashed-wire path"
    );
}

#[test]
fn partition_wires_partitions_thick_and_tapered_arcs() {
    use crate::scene::model::wire_model::TangentGeom;

    // Wide arc with pick triangles
    let mut wide_arc = WireModel::default();
    wide_arc.tangent_geoms.push(TangentGeom::Arc {
        center: [10.0, 20.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 25.0,
        start_angle: 0.0,
        end_angle: std::f64::consts::PI,
    });
    wide_arc.world_width = 8.0;
    wide_arc.pick_tris = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    wide_arc.pick_tris_low = vec![[0.0; 3]; 3];

    // Tapered arc
    let mut tapered_arc = WireModel::default();
    tapered_arc.tangent_geoms.push(TangentGeom::Arc {
        center: [50.0, 60.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 15.0,
        start_angle: 0.5,
        end_angle: 2.5,
    });
    tapered_arc.world_width = 10.0;
    tapered_arc.taper_widths = vec![2.0, 10.0];

    let wires = vec![wide_arc, tapered_arc];
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let partitioned = partition_wires(&wires, &depth_map);

    assert_eq!(partitioned.circle_instances.len(), 2);
    assert_eq!(partitioned.regular.len(), 0);
    assert_eq!(partitioned.circle_instances[0].start_width, 8.0);
    assert_eq!(partitioned.circle_instances[0].params[3], 8.0);
    assert_eq!(partitioned.circle_instances[1].start_width, 2.0);
    assert_eq!(partitioned.circle_instances[1].params[3], 10.0);
}

fn plan_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
    let mut cam = Camera::default();
    cam.target = target;
    cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    (cam.view_proj_rte(bounds), cam.eye())
}

fn tilted_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
    let mut cam = Camera::default();
    cam.target = target;
    cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
    cam.rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, -0.9, 0.0, 0.5);
    cam.projection = Projection::Perspective;
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    (cam.view_proj_rte(bounds), cam.eye())
}

/// The chunked cull keeps exactly the ranges a per-slab cull keeps, in
/// plan, tilted, perspective and front views, near and far, with slabs in
/// drawing order along a path, scattered ones, empty ones, gaps in the
/// buffer and slabs with no finite bounds.
#[test]
fn the_chunked_cull_keeps_what_a_per_slab_cull_keeps() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut slabs = Vec::new();
    let mut offset = 0u32;
    for index in 0..5_000u32 {
        let len = (next() * 6.0) as u32;
        // Drawn along a path, as survey points and polylines are, with
        // every twentieth slab thrown somewhere else.
        let (x, y) = if index % 20 == 7 {
            (next() * 20_000.0 - 10_000.0, next() * 20_000.0 - 10_000.0)
        } else {
            (index as f64 * 3.0 - 7_500.0, (index as f64 * 0.01).sin() * 400.0)
        };
        let size = next() * 8.0;
        let aabb = if index % 997 == 3 {
            [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY]
        } else {
            [x as f32, y as f32, (x + size) as f32, (y + size) as f32]
        };
        let z = if index % 3 == 0 {
            [0.0, 0.0]
        } else {
            [-(next() * 5.0) as f32, (next() * 5.0) as f32]
        };
        slabs.push(cull_entry(offset, len, aabb, z));
        // Tombstones and hidden runs leave gaps between live slabs.
        offset += len + u32::from(index % 11 == 0) * 4;
    }
    // The arena hands its slabs over in map order.
    let mut shuffled = slabs.clone();
    shuffled.reverse();
    let index = WireCullIndex::new(shuffled.iter().copied());

    let views = [
        plan_camera(glam::DVec3::ZERO, 20_000.0),
        plan_camera(glam::DVec3::ZERO, 2_000.0),
        plan_camera(glam::DVec3::new(-6_000.0, 100.0, 0.0), 300.0),
        plan_camera(glam::DVec3::new(4_000.0, -300.0, 0.0), 40.0),
        plan_camera(glam::DVec3::new(90_000.0, 0.0, 0.0), 10.0),
        tilted_camera(glam::DVec3::ZERO, 3_000.0),
        tilted_camera(glam::DVec3::new(2_000.0, 0.0, 0.0), 200.0),
        perspective_camera(5_000.0),
        perspective_camera(50.0),
        front_camera(glam::DVec3::ZERO, 1_000.0),
    ];
    let mut kept_some = 0;
    for (number, (view, eye)) in views.into_iter().enumerate() {
        let chunked = index.visible(view, eye, 800, 600);
        kept_some += usize::from(!chunked.is_empty());
        assert_eq!(
            chunked,
            visible_wire_ranges(slabs.iter().copied(), view, eye, 800, 600),
            "view {number}",
        );
        // The same with some slabs hidden: single ones, neighbours and many.
        for (every, run) in [(97, 1), (40, 7), (3, 1), (1, 1)] {
            let hides = |at: usize| at % every < run;
            let barriers: Vec<(u32, u32)> = slabs.iter().enumerate().filter(|(at, _)| hides(*at)).map(|(_, slab)| (slab.inst_off, slab.inst_off + slab.inst_len)).collect();
            let shown = slabs.iter().enumerate().filter(|(at, _)| !hides(*at)).map(|(_, slab)| *slab);
            assert_eq!(
                index.visible_around(&barriers, view, eye, 800, 600),
                visible_wire_ranges_around(shown, &barriers, view, eye, 800, 600),
                "view {number}, {run} of {every} hidden",
            );
        }
    }
    assert!(kept_some >= 8, "most views must keep something to compare");
}

fn cull_entry(inst_off: u32, inst_len: u32, aabb: [f32; 4], z: [f32; 2]) -> WireCullSlab {
    WireCullSlab {
        inst_off,
        inst_len,
        aabb,
        z,
    }
}

fn front_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
    let mut cam = Camera::default();
    cam.target = target;
    cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
    cam.rotation = glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    cam.projection = Projection::Orthographic;
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    (cam.view_proj_rte(bounds), cam.eye())
}

/// A perspective view from `(0, 0, eye_z)` looking down at the XY plane.
fn perspective_camera(eye_z: f64) -> (glam::Mat4, glam::DVec3) {
    let cam = Camera {
        target: glam::DVec3::ZERO,
        rotation: glam::Quat::IDENTITY,
        distance: eye_z as f32,
        projection: Projection::Perspective,
        ..Camera::default()
    };
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    (cam.view_proj_rte(bounds), cam.eye())
}

#[test]
fn visible_wire_ranges_culls_plan_view_slabs_outside_the_viewport() {
    let (view, eye) = plan_camera(glam::DVec3::ZERO, 100.0);
    let slabs = [
        cull_entry(0, 10, [-10.0, -10.0, 10.0, 10.0], [0.0, 0.0]),
        cull_entry(10, 10, [5_000.0, 5_000.0, 5_010.0, 5_010.0], [0.0, 0.0]),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10)]
    );
}

#[test]
fn visible_wire_ranges_merges_slabs_that_touch_in_submission_order() {
    let (view, eye) = plan_camera(glam::DVec3::ZERO, 100_000.0);
    let slabs = [
        cull_entry(40, 10, [-90.0, 0.0, -80.0, 10.0], [0.0, 0.0]),
        cull_entry(0, 10, [0.0, 0.0, 10.0, 10.0], [0.0, 0.0]),
        cull_entry(20, 20, [20.0, 0.0, 30.0, 10.0], [0.0, 0.0]),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10), (20, 50)]
    );
}

#[test]
fn non_plan_views_cull_slabs_outside_the_frustum() {
    let (view, eye) = tilted_camera(glam::DVec3::ZERO, 500.0);
    let slabs = [
        cull_entry(0, 10, [-10.0, -10.0, 10.0, 10.0], [-1.0, 1.0]),
        cull_entry(
            10,
            10,
            [500_000.0, 500_000.0, 500_010.0, 500_010.0],
            [0.0, 0.0],
        ),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10)]
    );
}

#[test]
fn elevated_wires_stay_drawn_in_a_front_view() {
    let (view, eye) = front_camera(glam::DVec3::new(0.0, 0.0, 50.0), 10.0);
    let slabs = [
        // The footprint alone sits far below this view; the wires span
        // z 40..60, which is what the camera sees.
        cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [40.0, 60.0]),
        cull_entry(10, 10, [5_000.0, -5.0, 5_010.0, 5.0], [40.0, 60.0]),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10)]
    );
}

#[test]
fn front_view_tests_the_whole_depth_extent() {
    let (view, eye) = front_camera(glam::DVec3::new(0.0, 0.0, 50.0), 10.0);
    let slabs = [
        // Its near face is 50 units below the view; the far face is the
        // only part on screen.
        cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [0.0, 60.0]),
        // Entirely above the view.
        cull_entry(10, 10, [-5.0, -5.0, 5.0, 5.0], [100.0, 120.0]),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10)]
    );
}

#[test]
fn perspective_view_keeps_boxes_that_cross_the_eye_plane() {
    let (view, eye) = perspective_camera(100.0);
    let slabs = [
        // Crosses the eye plane: the far corners mirror on screen, so the
        // box cannot be bounded and must stay drawn (#64).
        cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [30.0, 200.0]),
        // Entirely behind the eye.
        cull_entry(10, 10, [-5.0, -5.0, 5.0, 5.0], [200.0, 210.0]),
        // In front of it, filling the view.
        cull_entry(20, 10, [-5.0, -5.0, 5.0, 5.0], [-5.0, 5.0]),
        // Straddles it too, but its footprint is far off screen: still
        // kept, because no bound can say where the mirrored part lands.
        cull_entry(50, 10, [5_000.0, 5_000.0, 5_010.0, 5_010.0], [30.0, 200.0]),
    ];
    assert_eq!(
        visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
        vec![(0, 10), (20, 30), (50, 60)]
    );
}
