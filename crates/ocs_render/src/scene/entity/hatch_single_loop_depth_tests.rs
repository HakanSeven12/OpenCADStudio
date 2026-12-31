use super::*;
use document::entities::{BoundaryEdge, BoundaryPath, HatchStyleType, PolylineEdge};
use document::types::Vector2;

fn single_loop_hatch(style: HatchStyleType, flags: bool) -> Box<document::entities::Hatch> {
    let mut hatch = Box::new(document::entities::Hatch::new());
    hatch.style = style;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(10.0, 0.0),
            Vector2::new(10.0, 10.0),
            Vector2::new(0.0, 10.0),
        ],
        true,
    )));
    if flags {
        path.flags.set_external(true);
    }
    hatch.paths.push(path);
    hatch
}

#[test]
fn an_unflagged_single_loop_is_kept_in_every_style() {
    // No flag decides: the depth is the only remaining caller here, and it
    // is zero. The model must build for all three styles.
    for style in [
        HatchStyleType::Normal,
        HatchStyleType::Outer,
        HatchStyleType::Ignore,
    ] {
        let hatch = single_loop_hatch(style, false);
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
            .unwrap_or_else(|| panic!("{style:?}: single boundary loop must render"));
        let exterior = model
            .boundary_exterior
            .as_ref()
            .expect("loop exterior flags stored");
        assert_eq!(
            exterior.as_ref(),
            &[true],
            "{style:?}: sole loop is exterior"
        );
        let (_, fill_mesh) = model.fill_mesh();
        assert!(!fill_mesh.is_empty(), "{style:?}: fill mesh is built");
    }
}

/// An Outer hatch whose island is stored without flags, as the band of
/// a bent bar is (#3503): the island still cuts its hole.
#[test]
fn an_unflagged_first_island_cuts_its_hole_in_an_outer_hatch() {
    let mut hatch = single_loop_hatch(HatchStyleType::Outer, true);
    let mut island = BoundaryPath::new();
    island.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        vec![
            Vector2::new(2.0, 2.0),
            Vector2::new(8.0, 2.0),
            Vector2::new(8.0, 8.0),
            Vector2::new(2.0, 8.0),
        ],
        true,
    )));
    hatch.paths.push(island);
    let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
        .expect("the hatch renders");
    let exterior = model
        .boundary_exterior
        .as_ref()
        .expect("loop exterior flags stored");
    assert_eq!(exterior.as_ref(), &[true, false], "the island is kept as a hole");
}

#[test]
fn a_flagged_single_loop_is_kept_in_every_style() {
    for style in [
        HatchStyleType::Normal,
        HatchStyleType::Outer,
        HatchStyleType::Ignore,
    ] {
        let hatch = single_loop_hatch(style, true);
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
            .unwrap_or_else(|| panic!("{style:?}: flagged sole loop must render"));
        let (_, fill_mesh) = model.fill_mesh();
        assert!(!fill_mesh.is_empty(), "{style:?}: fill mesh is built");
    }
}
