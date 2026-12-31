//! Constrained triangulations: they cover what the rings enclose, once, and keep the rings.

use super::constrained::{splitting_crossings, ConstrainedMesh, ConstrainedTriangle};

fn square(low: f64, high: f64) -> Vec<[f64; 2]> {
    vec![[low, low], [high, low], [high, high], [low, high]]
}

fn area(triangles: &[ConstrainedTriangle]) -> f64 {
    triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.parameters;
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
        })
        .sum()
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-9, "{got}, not {want}");
}

#[test]
fn a_square_with_a_hole_is_covered_but_for_the_hole() {
    let mesh = ConstrainedMesh::new(&[square(0.0, 10.0), square(3.0, 7.0)]).unwrap();
    let triangles = mesh.triangles();
    near(area(&triangles), 100.0 - 16.0);
    // Euler: 8 corners and one hole make 8 + 2 - 2 triangles, each ring side in one of them.
    assert_eq!(triangles.len(), 8);
    assert_eq!(triangles.iter().flat_map(|t| t.constraints).filter(|c| *c).count(), 8);
}

#[test]
fn an_inserted_point_divides_the_triangles_and_a_repeated_one_does_not() {
    let mut mesh = ConstrainedMesh::new(&[square(0.0, 10.0)]).unwrap();
    assert_eq!(mesh.triangles().len(), 2);
    assert_eq!(mesh.insert([4.0, 3.0]), Some(true));
    assert_eq!(mesh.insert([4.0, 3.0]), Some(false));
    let triangles = mesh.triangles();
    assert_eq!(triangles.len(), 4);
    near(area(&triangles), 100.0);
    assert_eq!(mesh.insert([f64::NAN, 0.0]), None);
}

#[test]
fn constrained_lines_are_never_crossed_by_a_triangle() {
    let mut mesh = ConstrainedMesh::new(&[square(0.0, 10.0)]).unwrap();
    // Each line adds its two ends; the second also the point where it crosses the first.
    assert_eq!(mesh.constrain([0.0, 5.0], [10.0, 5.0]), Some(2));
    assert_eq!(mesh.constrain([5.0, 0.0], [5.0, 10.0]), Some(3));
    let triangles = mesh.triangles();
    near(area(&triangles), 100.0);
    for axis in 0..2 {
        for t in &triangles {
            let below = t.parameters.iter().any(|p| p[axis] < 5.0 - 1e-9);
            let above = t.parameters.iter().any(|p| p[axis] > 5.0 + 1e-9);
            assert!(!(below && above), "{t:?} crosses {axis}");
        }
    }
    // A line to itself is only its point.
    assert_eq!(mesh.constrain([2.0, 2.0], [2.0, 2.0]), Some(1));
}

/// Two squares sharing a corner quarter: refused as they are, and split where they cross on
/// request, what lies in both of them left out.
#[test]
fn crossing_rings_are_refused_unless_they_may_be_split() {
    let rings = [square(0.0, 10.0), square(5.0, 15.0)];
    assert!(ConstrainedMesh::new(&rings).is_none());
    let split = splitting_crossings(|| ConstrainedMesh::new(&rings)).unwrap();
    near(area(&split.triangles()), 100.0 + 100.0 - 2.0 * 25.0);
    assert!(ConstrainedMesh::new(&rings).is_none(), "the leave to split ends with the call");
}

#[test]
fn rings_that_enclose_nothing_are_refused() {
    assert!(ConstrainedMesh::new(&[]).is_none());
    assert!(ConstrainedMesh::new(&[vec![[0.0, 0.0], [1.0, 0.0]]]).is_none());
    assert!(ConstrainedMesh::new(&[vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]]).is_none());
    assert!(ConstrainedMesh::new(&[vec![[0.0, 0.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]]).is_none());
    // A ring closed by its first point again is the ring.
    let closed = ConstrainedMesh::new(&[vec![[0.0, 0.0], [2.0, 0.0], [0.0, 2.0], [0.0, 0.0]]]).unwrap();
    near(area(&closed.triangles()), 2.0);
}
