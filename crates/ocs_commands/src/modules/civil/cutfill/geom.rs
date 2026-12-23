//! Small geometry helpers more than one part of the crate needs.

use ocs_tin::Vector2;

/// How near a point has to be to a line to count as on it.
const EPS: f64 = 1e-9;

/// The plan area of a closed polygon, in square drawing units.
pub fn polygon_area(points: &[Vector2]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut twice = 0.0;
    for k in 0..points.len() {
        let a = points[k];
        let b = points[(k + 1) % points.len()];
        twice += a.x * b.y - b.x * a.y;
    }
    twice.abs() / 2.0
}

/// The plan area of a triangle, in square drawing units.
pub fn triangle_area(a: Vector2, b: Vector2, c: Vector2) -> f64 {
    ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0
}

/// Whether a plan point is inside a closed polygon; a point on its edge counts
/// as inside.
pub fn point_in_polygon(point: Vector2, ring: &[Vector2]) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let mut inside = false;
    for k in 0..ring.len() {
        let a = ring[k];
        let b = ring[(k + 1) % ring.len()];
        if on_segment(point, a, b) {
            return true;
        }
        // The crossing test: a ray from the point towards +x crosses the edge.
        if (a.y > point.y) != (b.y > point.y) {
            let t = (point.y - a.y) / (b.y - a.y);
            if point.x < a.x + t * (b.x - a.x) {
                inside = !inside;
            }
        }
    }
    inside
}

/// Whether a point lies on the line from a to b.
fn on_segment(point: Vector2, a: Vector2, b: Vector2) -> bool {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let cross = dx * (point.y - a.y) - dy * (point.x - a.x);
    let length = dx.hypot(dy);
    if cross.abs() > EPS * length {
        return false;
    }
    let along = ((point.x - a.x) * dx + (point.y - a.y) * dy) / (length * length);
    (-EPS..=1.0 + EPS).contains(&along)
}

/// A vector turned anticlockwise by `degrees`.
pub fn turn(direction: [f64; 2], degrees: f64) -> [f64; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [direction[0] * c - direction[1] * s, direction[0] * s + direction[1] * c]
}

/// The angle of a direction, anticlockwise from east, in degrees.
pub fn angle_of(direction: [f64; 2]) -> f64 {
    direction[1].atan2(direction[0]).to_degrees()
}
