//! Fitting a plane to a set of points.
//!
//! The building search and the slope step of the cloth filter both need a
//! plane through a group of points.

use ocs_geom::space::cross;

/// A plane in space.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    /// A point on the plane, the middle of the fitted points.
    pub origin: [f64; 3],
    /// The unit normal of the plane.
    pub normal: [f64; 3],
    /// The root mean square distance of the fitted points from the plane.
    pub rms: f64,
    /// Twice the largest sideways distance of a fitted point from the middle.
    pub diameter: f64,
}

impl Plane {
    /// The distance of a point from the plane.
    pub fn distance(&self, point: &[f64; 3]) -> f64 {
        let d = (point[0] - self.origin[0]) * self.normal[0]
            + (point[1] - self.origin[1]) * self.normal[1]
            + (point[2] - self.origin[2]) * self.normal[2];
        d.abs()
    }
}

/// Fit a plane to the points by least squares.
///
/// The points are given as easting, northing and height. The fit fails when
/// there are fewer than three points or when the points lie almost on one
/// line, because the plane would then be undefined.
pub fn fit_plane(points: &[[f64; 3]]) -> Option<Plane> {
    if points.len() < 3 {
        return None;
    }
    let count = points.len() as f64;
    let mut origin = [0.0f64; 3];
    for point in points {
        for k in 0..3 {
            origin[k] += point[k];
        }
    }
    for value in origin.iter_mut() {
        *value /= count;
    }

    let mut covariance = [[0.0f64; 3]; 3];
    for point in points {
        let d = [point[0] - origin[0], point[1] - origin[1], point[2] - origin[2]];
        for i in 0..3 {
            for j in 0..3 {
                covariance[i][j] += d[i] * d[j];
            }
        }
    }
    for row in covariance.iter_mut() {
        for value in row.iter_mut() {
            *value /= count;
        }
    }

    let mut diameter = 0.0f64;
    for point in points {
        let dx = point[0] - origin[0];
        let dy = point[1] - origin[1];
        diameter = diameter.max((dx * dx + dy * dy).sqrt());
    }

    plane_of(origin, covariance, 2.0 * diameter)
}

/// The plane through points with this middle and this spread around it; none
/// when the points lie almost on one line.
pub fn plane_of(origin: [f64; 3], covariance: [[f64; 3]; 3], diameter: f64) -> Option<Plane> {
    let (values, vectors) = eigen3(covariance);
    // The points lie on one line when the second smallest value is far
    // smaller than the largest one.
    if values[2] > 0.0 && values[1] <= values[2] * 1e-6 {
        return None;
    }
    let mut smallest = 0;
    for i in 1..3 {
        if values[i] < values[smallest] {
            smallest = i;
        }
    }

    Some(Plane {
        origin,
        normal: vectors[smallest],
        rms: values[smallest].max(0.0).sqrt(),
        diameter,
    })
}

/// The eigenvalues and eigenvectors of a small symmetric matrix.
///
/// The values come back from the smallest to the largest. Every eigenvector is
/// one row of the returned matrix.
fn eigen3(input: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let off_diagonal = input[0][1] * input[0][1]
        + input[0][2] * input[0][2]
        + input[1][2] * input[1][2];
    if off_diagonal <= f64::EPSILON {
        return (
            [input[0][0], input[1][1], input[2][2]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        );
    }

    let trace = (input[0][0] + input[1][1] + input[2][2]) / 3.0;
    let spread = (input[0][0] - trace).powi(2)
        + (input[1][1] - trace).powi(2)
        + (input[2][2] - trace).powi(2)
        + 2.0 * off_diagonal;
    let size = (spread / 6.0).sqrt();
    if size <= 0.0 {
        return (
            [input[0][0], input[1][1], input[2][2]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        );
    }

    let mut scaled = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            scaled[i][j] = (input[i][j] - if i == j { trace } else { 0.0 }) / size;
        }
    }
    let half = (determinant(&scaled) / 2.0).clamp(-1.0, 1.0);
    let angle = half.acos() / 3.0;
    let largest = trace + 2.0 * size * angle.cos();
    let smallest = trace + 2.0 * size * (angle + 2.0 * std::f64::consts::PI / 3.0).cos();
    let middle = 3.0 * trace - largest - smallest;
    let values = [smallest, middle, largest];

    let mut vectors = [[0.0f64; 3]; 3];
    for (k, value) in values.iter().enumerate() {
        let lambda = *value;
        let rows = [
            [input[0][0] - lambda, input[0][1], input[0][2]],
            [input[1][0], input[1][1] - lambda, input[1][2]],
            [input[2][0], input[2][1], input[2][2] - lambda],
        ];
        let mut best = [0.0f64; 3];
        let mut best_length = 0.0f64;
        for (a, b) in [(0usize, 1usize), (0, 2), (1, 2)] {
            let candidate = cross(rows[a], rows[b]);
            let length =
                (candidate[0] * candidate[0] + candidate[1] * candidate[1] + candidate[2] * candidate[2])
                    .sqrt();
            if length > best_length {
                best_length = length;
                best = candidate;
            }
        }
        if best_length > 0.0 {
            vectors[k] = [best[0] / best_length, best[1] / best_length, best[2] / best_length];
        }
    }
    (values, vectors)
}

/// The determinant of a small matrix.
fn determinant(matrix: &[[f64; 3]; 3]) -> f64 {
    matrix[0][0] * (matrix[1][1] * matrix[2][2] - matrix[1][2] * matrix[2][1])
        - matrix[0][1] * (matrix[1][0] * matrix[2][2] - matrix[1][2] * matrix[2][0])
        + matrix[0][2] * (matrix[1][0] * matrix[2][1] - matrix[1][1] * matrix[2][0])
}

