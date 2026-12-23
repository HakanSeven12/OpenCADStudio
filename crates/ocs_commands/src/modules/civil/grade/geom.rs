//! Plan geometry: the straight line a section is taken on, and where two
//! straight pieces cross.

/// A straight line in plan: a point on it and the direction it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanLine {
    /// A point on the line.
    pub origin: [f64; 2],
    /// The direction it runs, a unit vector.
    pub direction: [f64; 2],
}

impl PlanLine {
    /// The line through `origin` running in the direction of `direction`;
    /// none when the direction has no length.
    pub fn new(origin: [f64; 2], direction: [f64; 2]) -> Option<PlanLine> {
        let length = direction[0].hypot(direction[1]);
        if !(length > 0.0 && length.is_finite()) {
            return None;
        }
        Some(PlanLine {
            origin,
            direction: [direction[0] / length, direction[1] / length],
        })
    }

    /// How far along the line the point is: positive in the direction the
    /// line runs, negative behind it.
    pub fn parameter_of(&self, point: [f64; 2]) -> f64 {
        (point[0] - self.origin[0]) * self.direction[0]
            + (point[1] - self.origin[1]) * self.direction[1]
    }

    /// Which side of the line the point is on: positive to the left of the
    /// direction the line runs.
    pub fn side_of(&self, point: [f64; 2]) -> f64 {
        (point[0] - self.origin[0]) * -self.direction[1]
            + (point[1] - self.origin[1]) * self.direction[0]
    }

    /// How much the side changes over a metre in the direction
    /// `direction`.
    pub fn side_step(&self, direction: [f64; 2]) -> f64 {
        -direction[0] * self.direction[1] + direction[1] * self.direction[0]
    }
}

/// How far a point is from a straight piece: the distance to the piece
/// itself, and not past its ends.
pub fn distance_to_piece(point: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let square = d[0] * d[0] + d[1] * d[1];
    if !square.is_finite() || square <= 0.0 {
        return ((point[0] - a[0]).powi(2) + (point[1] - a[1]).powi(2)).sqrt();
    }
    let along = ((point[0] - a[0]) * d[0] + (point[1] - a[1]) * d[1]) / square;
    let along = along.clamp(0.0, 1.0);
    let near = [a[0] + along * d[0], a[1] + along * d[1]];
    ((point[0] - near[0]).powi(2) + (point[1] - near[1]).powi(2)).sqrt()
}

/// Where two straight pieces cross in plan: none when they do not cross, or
/// when they only touch at an end.
pub fn crossing(a1: [f64; 2], a2: [f64; 2], b1: [f64; 2], b2: [f64; 2]) -> Option<[f64; 2]> {
    let r = [a2[0] - a1[0], a2[1] - a1[1]];
    let s = [b2[0] - b1[0], b2[1] - b1[1]];
    let d = [b1[0] - a1[0], b1[1] - a1[1]];
    let denominator = r[0] * s[1] - r[1] * s[0];
    if denominator == 0.0 {
        return None;
    }
    let t = (d[0] * s[1] - d[1] * s[0]) / denominator;
    let u = (d[0] * r[1] - d[1] * r[0]) / denominator;
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return None;
    }
    Some([a1[0] + t * r[0], a1[1] + t * r[1]])
}
