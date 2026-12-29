use super::*;

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Line, PolylineEdge, Wipeout};
use document::types::{Vector2, Vector3};

fn mask() -> EntityType {
    EntityType::Wipeout(Box::new(Wipeout::polygonal(
        &[
            Vector2::new(-1.0, -1.0),
            Vector2::new(1.0, -1.0),
            Vector2::new(1.0, 1.0),
            Vector2::new(-1.0, 1.0),
        ],
        0.5,
    )))
}

fn plain_line(x: f64) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(x, 0.0, 0.0),
        Vector3::new(x + 1.0, 1.0, 0.0),
    ))
}

/// A frozen-layer set is what takes the per-viewport path: with a null
/// viewport and no frozen layers the function answers from the model-space
/// cache instead, which is not the one under test.
fn frozen() -> HashSet<Handle> {
    let mut set: HashSet<Handle> = HashSet::default();
    set.insert(Handle::new(41));
    set
}

#[test]
fn moving_plain_geometry_keeps_the_viewport_masks() {
    let mut scene = Scene::new();
    scene.add_entity(mask());
    let frozen = frozen();
    let first = scene.wipeout_models_for_viewport(Handle::NULL, &frozen);
    assert_eq!(first.len(), 1, "the mask belongs in the built set");

    // A line is neither a WIPEOUT nor an INSERT, so it cannot have placed
    // or moved a mask: the set cached before it is still the right answer.
    scene.add_entity(plain_line(10.0));
    let second = scene.wipeout_models_for_viewport(Handle::NULL, &frozen);
    assert!(
        Arc::ptr_eq(&first, &second),
        "a plain-geometry edit rebuilt every mask in the drawing — 96 ms a \
             frame, 153 frames of one measured drag — because this cache \
             compared geometry_epoch outright instead of asking which \
             category changed"
    );
}

#[test]
fn adding_a_mask_still_rebuilds_the_viewport_masks() {
    let mut scene = Scene::new();
    scene.add_entity(mask());
    let frozen = frozen();
    let first = scene.wipeout_models_for_viewport(Handle::NULL, &frozen);

    scene.add_entity(mask());
    let second = scene.wipeout_models_for_viewport(Handle::NULL, &frozen);
    assert!(
        !Arc::ptr_eq(&first, &second),
        "holding the cache through a WIPEOUT edit would draw a stale mask"
    );
    assert_eq!(second.len(), 2, "both masks belong in the rebuilt set");
}

fn solid_fill() -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

/// Two viewports freezing layers that hold none of the drawing's masks or
/// fills draw the same of each: they get one set, which the sheet then
/// uploads once instead of once per viewport.
#[test]
fn viewports_drawing_the_same_masks_and_fills_share_one_set() {
    let mut scene = Scene::new();
    scene.add_entity(mask());
    scene.add_entity(solid_fill());
    let first_frozen = frozen();
    let mut second_frozen: HashSet<Handle> = HashSet::default();
    second_frozen.insert(Handle::new(42));

    let masks = scene.wipeout_models_for_viewport(Handle::NULL, &first_frozen);
    let same_masks = scene.wipeout_models_for_viewport(Handle::NULL, &second_frozen);
    assert_eq!(masks.len(), 1);
    assert!(Arc::ptr_eq(&masks, &same_masks), "equal masks are one set");

    let fills = scene.hatch_models_for_viewport(Handle::NULL, &first_frozen, false);
    let same_fills = scene.hatch_models_for_viewport(Handle::NULL, &second_frozen, false);
    assert_eq!(fills.len(), 1);
    assert!(Arc::ptr_eq(&fills, &same_fills), "equal fills are one set");
}

/// A set that draws something else is never handed out for another: after
/// a new mask, the viewports rebuild and share the new set, not the old.
#[test]
fn a_different_set_is_not_shared() {
    let mut scene = Scene::new();
    scene.add_entity(mask());
    let old = scene.wipeout_models_for_viewport(Handle::NULL, &frozen());
    scene.add_entity(mask());
    let mut other: HashSet<Handle> = HashSet::default();
    other.insert(Handle::new(42));
    let new = scene.wipeout_models_for_viewport(Handle::NULL, &other);
    assert_eq!(new.len(), 2);
    assert!(!Arc::ptr_eq(&old, &new));
}
