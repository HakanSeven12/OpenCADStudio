use super::*;

#[test]
fn resident_points_share_storage_and_detach_on_edit() {
    let points = vec![[1_000_000.125, 0.0, 0.0], [1_000_002.5, 1.0, 0.0]];
    let mut wires = [
        WireModel::solid_f64("1".into(), points.clone(), WireModel::WHITE, false),
        WireModel::solid_f64("2".into(), points, WireModel::WHITE, false),
    ];
    let original = wires[0].point_world(0, 1.0);
    WireModel::pack_resident_points(&mut wires);
    let (PointStorage::Shared { points: first, .. }, PointStorage::Shared { points: second, .. }) =
        (&wires[0].points.0, &wires[1].points.0)
    else {
        panic!("both point ranges should be packed");
    };
    assert!(std::sync::Arc::ptr_eq(first, second));
    assert_eq!(wires[0].point_world(0, 1.0), original);
    let snapshot = wires[0].clone();
    wires[0].points[0][0] += 10.0;
    assert_eq!(wires[1].point_world(0, 1.0), original);
    assert_eq!(snapshot.point_world(0, 1.0), original);
}

#[test]
fn resident_points_low_residuals_share_storage_and_detach_on_edit() {
    let planar_a = vec![[1_000_000.125_001, 2_000_000.375_002, 0.0], [1_000_001.5, 2_000_001.5, 0.0]];
    let planar_b = vec![[1_000_002.250_003, 2_000_002.625_004, 0.0]];
    let xyz_a = vec![[1_000_003.125_005, 2_000_003.375_006, 3_000_000.125_007]];
    let mut wires = [
        WireModel::solid_f64("1".into(), planar_a, WireModel::WHITE, false),
        WireModel::solid_f64("2".into(), planar_b, WireModel::WHITE, false),
        WireModel::solid_f64("3".into(), xyz_a, WireModel::WHITE, false),
    ];
    let orig_0 = wires[0].point_world(0, 1.0);
    let orig_1 = wires[1].point_world(0, 1.0);
    let orig_2 = wires[2].point_world(0, 1.0);
    WireModel::pack_resident_points(&mut wires);
    assert_eq!(wires[0].point_world(0, 1.0), orig_0);
    assert_eq!(wires[1].point_world(0, 1.0), orig_1);
    assert_eq!(wires[2].point_world(0, 1.0), orig_2);
    let snapshot_0 = wires[0].clone();
    std::sync::Arc::make_mut(&mut wires[0].geom)
        .points_low
        .dense_mut()[0][0] += 0.25;
    assert_ne!(wires[0].point_world(0, 1.0), orig_0);
    assert_eq!(snapshot_0.point_world(0, 1.0), orig_0);
    assert_eq!(wires[1].point_world(0, 1.0), orig_1);
    assert_eq!(wires[2].point_world(0, 1.0), orig_2);
}

#[test]
fn wire_name_from_u64_and_handle_are_inline_and_exact() {
    for value in [0_u64, 1, 42, 123_456_789, u64::MAX] {
        let name = WireName::from_u64(value);
        assert_eq!(name.heap_bytes(), 0);
        assert_eq!(name.as_str(), value.to_string());
        let from_handle = WireName::from_handle(document::Handle::new(value));
        assert_eq!(from_handle, name);
        assert_eq!(from_handle.heap_bytes(), 0);
    }
}
