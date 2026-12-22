//! A curve rebuilt with another degree and number of control vertices
//! (CVREBUILD on a spline): a least-squares fit to points along it.

use super::NurbsCurve3;

/// The knot span holding `u` (`knots[span] <= u < knots[span + 1]`, the last
/// span for the domain's end).
fn find_span(knots: &[f64], degree: usize, count: usize, u: f64) -> usize {
    if u >= knots[count] {
        return count - 1;
    }
    let (mut low, mut high) = (degree, count);
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

/// The `degree + 1` basis functions not zero at `u` in `span`.
fn basis(knots: &[f64], degree: usize, span: usize, u: f64) -> Vec<f64> {
    let mut values = vec![0.0; degree + 1];
    let mut left = vec![0.0; degree + 1];
    let mut right = vec![0.0; degree + 1];
    values[0] = 1.0;
    for j in 1..=degree {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let term = if denominator.abs() > 0.0 { values[r] / denominator } else { 0.0 };
            values[r] = saved + right[r + 1] * term;
            saved = left[j - r] * term;
        }
        values[j] = saved;
    }
    values
}

/// `matrix · x = rhs` for a square system, by elimination with partial
/// pivoting; `None` when it is singular.
fn solve(mut matrix: Vec<Vec<f64>>, mut rhs: Vec<[f64; 3]>) -> Option<Vec<[f64; 3]>> {
    let n = rhs.len();
    for column in 0..n {
        let pivot = (column..n).max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))?;
        if matrix[pivot][column].abs() < 1e-300 {
            return None;
        }
        matrix.swap(column, pivot);
        rhs.swap(column, pivot);
        let (above, below) = matrix.split_at_mut(column + 1);
        let pivot_row = &above[column];
        let pivot_rhs = rhs[column];
        for (values, target) in below.iter_mut().zip(&mut rhs[column + 1..]) {
            let factor = values[column] / pivot_row[column];
            if factor == 0.0 {
                continue;
            }
            for (value, pivot) in values[column..].iter_mut().zip(&pivot_row[column..]) {
                *value -= factor * pivot;
            }
            for (value, pivot) in target.iter_mut().zip(pivot_rhs) {
                *value -= factor * pivot;
            }
        }
    }
    let mut x = vec![[0.0; 3]; n];
    for row in (0..n).rev() {
        let mut value = rhs[row];
        for k in row + 1..n {
            for axis in 0..3 {
                value[axis] -= matrix[row][k] * x[k][axis];
            }
        }
        x[row] = value.map(|v| v / matrix[row][row]);
    }
    Some(x)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl NurbsCurve3 {
    /// This curve rebuilt as a non-rational curve of `degree` with `count`
    /// control vertices, and the largest distance from this curve to it.
    ///
    /// The new curve starts and ends where this one does and fits points
    /// along it in the least-squares sense (chord-length parameters, knots
    /// placed by averaging them). A closed curve stays closed through its
    /// start point, without tangent continuity there. `None` for a degree
    /// of 0, fewer than `degree + 1` or than two vertices.
    pub fn rebuilt(&self, degree: usize, count: usize) -> Option<(Self, f64)> {
        if degree == 0 || count < 2 || count <= degree {
            return None;
        }
        let (from, to) = self.domain();
        let samples = (count * 12).clamp(200, 4000);
        let points: Vec<[f64; 3]> = (0..=samples)
            .map(|k| self.point_at_knot(from + (to - from) * k as f64 / samples as f64))
            .collect();
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        let mut stations = vec![0.0; points.len()];
        for k in 1..points.len() {
            stations[k] = stations[k - 1] + distance(points[k - 1], points[k]);
        }
        let length = *stations.last()?;
        if length <= 0.0 {
            return None;
        }
        let t: Vec<f64> = stations.iter().map(|s| s / length).collect();

        // Clamped knots, the inner ones averaged from the parameters.
        let n = count - 1;
        let m = samples;
        let mut knots = vec![0.0; degree + 1];
        let d = (m + 1) as f64 / (n - degree + 1) as f64;
        for j in 1..=n - degree {
            let i = (j as f64 * d).floor() as usize;
            let alpha = j as f64 * d - i as f64;
            let i = i.clamp(1, m);
            knots.push((1.0 - alpha) * t[i - 1] + alpha * t[i]);
        }
        knots.extend(std::iter::repeat_n(1.0, degree + 1));

        let first = points[0];
        let last = points[m];
        let mut control = vec![first; count];
        control[n] = last;
        if n > 1 {
            // Normal equations for the inner vertices 1..n.
            let inner = n - 1;
            let mut matrix = vec![vec![0.0; inner]; inner];
            let mut rhs = vec![[0.0; 3]; inner];
            for k in 1..m {
                let span = find_span(&knots, degree, count, t[k]);
                let values = basis(&knots, degree, span, t[k]);
                let mut residual = points[k];
                for (r, value) in values.iter().enumerate() {
                    let index = span - degree + r;
                    let fixed = if index == 0 {
                        Some(first)
                    } else if index == n {
                        Some(last)
                    } else {
                        None
                    };
                    if let Some(p) = fixed {
                        for axis in 0..3 {
                            residual[axis] -= value * p[axis];
                        }
                    }
                }
                for (r, a) in values.iter().enumerate() {
                    let row = span - degree + r;
                    if row == 0 || row == n {
                        continue;
                    }
                    for axis in 0..3 {
                        rhs[row - 1][axis] += a * residual[axis];
                    }
                    for (c, b) in values.iter().enumerate() {
                        let column = span - degree + c;
                        if column != 0 && column != n {
                            matrix[row - 1][column - 1] += a * b;
                        }
                    }
                }
            }
            let solved = solve(matrix, rhs)?;
            control[1..n].copy_from_slice(&solved);
        }
        let rebuilt = Self::new_strict(degree, control, knots, vec![1.0; count])?;
        let deviation = points
            .iter()
            .map(|&p| distance(p, rebuilt.point_at_knot(rebuilt.parameter_at(p))))
            .fold(0.0, f64::max);
        Some((rebuilt, deviation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebuild_keeps_the_ends_and_says_how_far_it_moved() {
        // A cubic with many vertices along a gentle arc, rebuilt with fewer.
        let points: Vec<[f64; 3]> = (0..=20)
            .map(|k| {
                let a = k as f64 / 20.0 * std::f64::consts::FRAC_PI_2;
                [100.0 * a.cos(), 100.0 * a.sin(), 0.0]
            })
            .collect();
        let curve = NurbsCurve3::from_control_polygon(3, &points, false).unwrap();
        let (rebuilt, deviation) = curve.rebuilt(3, 6).unwrap();
        assert_eq!(rebuilt.degree(), 3);
        assert_eq!(rebuilt.control_points().len(), 6);
        let (a, b) = curve.domain();
        assert!(distance(rebuilt.point_at(0.0), curve.point_at_knot(a)) < 1e-9);
        assert!(distance(rebuilt.point_at(1.0), curve.point_at_knot(b)) < 1e-9);
        assert!(deviation < 0.2, "{deviation}");

        // Degree 1: straight lines between the vertices, further off.
        let (lines, coarse) = curve.rebuilt(1, 4).unwrap();
        assert_eq!(lines.degree(), 1);
        assert!(coarse > deviation && coarse < 10.0, "{coarse}");

        assert!(curve.rebuilt(3, 3).is_none());
        assert!(curve.rebuilt(0, 5).is_none());
    }
}
