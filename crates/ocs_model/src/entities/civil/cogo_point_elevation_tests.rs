use document::classes::aec::civil as c3d;
use document::entities::ExtendedEntityData;
use document::types::Vector3;
use document::EntityType;

/// Every height the point at `z` draws at: marker, fills and label.
fn drawn_heights(z: f64) -> Vec<f64> {
    let mut doc = document::Document::new();
    let h = c3d::add_cogo_point(&mut doc, Some(1), Vector3::new(1000.0, 2000.0, z), Some("SPOT"), None, None).unwrap();
    let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("a COGO point") };
    let ExtendedEntityData::Civil(data) = &x.data else { panic!("a civil entity") };
    let out = super::decoded(data, h.value(), &doc).expect("the point draws");
    out.polylines
        .iter()
        .flat_map(|p| p.points.iter().map(|p| p[2]))
        .chain(out.fills.iter().flat_map(|f| f.tris.iter().map(|p| p[2])))
        .chain(out.texts.iter().map(|t| t.position[2]))
        .collect()
}

#[test]
fn a_point_draws_at_its_elevation() {
    let heights = drawn_heights(25.3);
    assert!(!heights.is_empty(), "a marker or a label");
    assert!(heights.iter().all(|z| *z == 25.3), "{heights:?}");
}

#[test]
fn a_point_below_zero_draws_below_zero() {
    assert!(drawn_heights(-1.25).iter().all(|z| *z == -1.25));
}

#[test]
fn a_point_without_an_elevation_draws_at_zero() {
    assert!(drawn_heights(c3d::NO_ELEVATION).iter().all(|z| *z == 0.0));
}
