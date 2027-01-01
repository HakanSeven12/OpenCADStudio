use super::*;
use std::hash::Hasher;

fn signature(wires: &[WireModel]) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    hash_preview_wires(wires, &mut h);
    h.finish()
}

#[test]
fn preview_signature_tracks_content_instead_of_allocations() {
    let wires = Arc::new(vec![WireModel::solid_f64(
        "rubber_band".into(),
        vec![[6_000_000.0, 0.0, 0.0], [6_000_010.0, 1.0, 0.0]],
        WireModel::CYAN,
        false,
    )]);
    let mut rebuilt = Arc::new(wires.as_ref().clone());
    assert!(!Arc::ptr_eq(&wires, &rebuilt));
    assert_eq!(signature(&wires), signature(&rebuilt));
    // Sub-f32 motion must still invalidate at large world coordinates.
    Arc::make_mut(&mut rebuilt)[0].points_low.dense_mut()[1][0] += 0.001;
    assert_ne!(signature(&wires), signature(&rebuilt));
    let mut style = wires.as_ref().clone();
    style[0].color = WireModel::WHITE;
    assert_ne!(signature(&wires), signature(&style));
    assert_ne!(signature(&wires), signature(&[]));
}
