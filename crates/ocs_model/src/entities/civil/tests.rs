use super::*;

#[test]
fn pipe_walls_stop_at_structures() {
    let v = |x: f64, y: f64| Vector2::new(x, y);
    // A wall from x = 0 to 10 along y = 0.5, through a manhole of
    // radius 1 at the start and a box structure around the end.
    let footprints = [
        Footprint::Circle(v(0.0, 0.0), 1.0),
        Footprint::Box(v(9.0, -2.0), v(11.0, 2.0)),
    ];
    let kept = outside_footprints(v(0.0, 0.5), v(10.0, 0.5), &footprints);
    assert_eq!(kept.len(), 1);
    let (a, b) = kept[0];
    assert!((a.x - 0.75f64.sqrt()).abs() < 1e-9 && (a.y - 0.5).abs() < 1e-9);
    assert!((b.x - 9.0).abs() < 1e-9);
    assert!(footprints[0].contains(v(0.2, 0.2)) && !footprints[1].contains(v(8.0, 0.0)));
}
