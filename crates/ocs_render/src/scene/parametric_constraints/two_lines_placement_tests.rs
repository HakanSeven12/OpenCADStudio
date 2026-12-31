use super::two_lines_placement;
use glam::DVec3;

fn p(x: f64, y: f64) -> DVec3 {
    DVec3::new(x, y, 0.0)
}

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).length() < 1.0e-2
}

// Measured on the reference: first line (200,0)-(300,0) picked at its
// midpoint, the second line as listed, and where it ended up.
#[test]
fn follows_the_reference_measurements() {
    let first = [p(200.0, 0.0), p(300.0, 0.0)];
    let pick = p(250.0, 0.0);
    let cases = [
        (
            [p(0.0, 0.0), p(100.0, 50.0)],
            [p(0.0, -111.803), p(111.803, -111.803)],
        ),
        (
            [p(0.0, 40.0), p(100.0, 90.0)],
            [p(0.0, 147.58), p(111.803, 147.58)],
        ),
        (
            [p(100.0, 0.0), p(200.0, 50.0)],
            [p(100.0, -67.08), p(211.803, -67.08)],
        ),
        (
            [p(-100.0, 0.0), p(0.0, 50.0)],
            [p(-100.0, -156.52), p(11.803, -156.52)],
        ),
        (
            [p(0.0, 0.0), p(200.0, 100.0)],
            [p(0.0, -111.8), p(223.607, -111.8)],
        ),
        (
            [p(0.0, 0.0), p(79.0569, 79.0569)],
            [p(0.0, -176.78), p(111.803, -176.78)],
        ),
        (
            [p(0.0, 0.0), p(100.0, -50.0)],
            [p(0.0, -111.8), p(111.803, -111.8)],
        ),
        (
            [p(100.0, 50.0), p(0.0, 0.0)],
            [p(100.0, 111.8), p(-11.803, 111.8)],
        ),
        (
            [p(0.0, 20.0), p(100.0, 70.0)],
            [p(0.0, 129.69), p(111.803, 129.69)],
        ),
    ];
    for (second, expected) in cases {
        let placed = two_lines_placement(first, pick, second).expect("a placement");
        assert!(
            close(placed[0], expected[0]) && close(placed[1], expected[1]),
            "{second:?} -> {placed:?}, expected {expected:?}"
        );
    }
    // The first line picked near its end: the distance grows with it.
    let placed =
        two_lines_placement(first, p(290.0, 0.0), [p(0.0, 0.0), p(100.0, 50.0)]).unwrap();
    assert!(close(placed[0], p(0.0, -129.69)));
    // A slanted first line: the second line's start keeps its place along it.
    let placed = two_lines_placement(
        [p(500.0, 300.0), p(600.0, 350.0)],
        p(550.0, 325.0),
        [p(400.0, 300.0), p(500.0, 300.0)],
    )
    .unwrap();
    assert!(
        close(placed[0], p(408.82, 282.36)) && close(placed[1], p(498.26, 327.08)),
        "{placed:?}"
    );
}
