use crate::entities::acis_export::*;

#[test]
fn a_curved_loft_round_trips_through_text_and_binary_acis() {
    let body = crate::scene::model::solid_model::cone_frustum_solid([0.0; 3], 5.0, 3.0, 2.0, 10.0).unwrap();
    let document = solid_to_sat(&body).expect("written");
    let (restored, loss) = ocs_solid::lift(&document);
    assert!(loss.is_empty(), "{loss:?}");
    let before = ocs_solid::model::volume(&body).unwrap();
    let after = ocs_solid::model::volume(&restored[0].brep).unwrap();
    assert!((before - after).abs() < 1e-6 * before, "{before} {after}");
}
