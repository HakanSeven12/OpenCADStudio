//! The upright cut used by Quick Profile.
use super::*;

const CYLINDER: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/ifc-xref/horizontal-cylinder.ifc"
));

#[test]
fn an_upright_cut_gives_distance_along_and_height() {
    // A cylinder of radius 1 along +X from 0 to 4, its axis 1.5 up.
    let model = load_model(CYLINDER).unwrap();
    assert_eq!(model.anchor(), [0., 0., 0.]);
    // Across it at X 2, from 5 m on its -Y side, looking along +Y.
    let cut = model.upright_cut([2., -5.], [0., 1.]).unwrap();
    assert!(cut.len() >= 8, "{cut:?}");
    let wanted = model.object_boxes().next().unwrap().0;
    for (ends, sources) in &cut {
        assert_eq!(sources, &vec![wanted]);
        for [along, height] in ends {
            let r = (along - 5.).hypot(height - 1.5);
            assert!((0.95..=1.0 + 1e-6).contains(&r), "{along} {height}");
        }
    }
    // Along the cylinder, its whole length shows, low and high.
    let cut = model.upright_cut([-1., 0.], [1., 0.]).unwrap();
    let alongs: Vec<f64> = cut.iter().flat_map(|(e, _)| e.map(|p| p[0])).collect();
    let heights: Vec<f64> = cut.iter().flat_map(|(e, _)| e.map(|p| p[1])).collect();
    let min = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
    let max = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max);
    assert!((min(&alongs) - 1.).abs() < 1e-6 && (max(&alongs) - 5.).abs() < 1e-6, "{alongs:?}");
    assert!((min(&heights) - 0.5).abs() < 1e-6 && (max(&heights) - 2.5).abs() < 1e-6, "{heights:?}");
    // A plane that misses it cuts nothing.
    assert!(model.upright_cut([0., 3.], [1., 0.]).unwrap().is_empty());
}
