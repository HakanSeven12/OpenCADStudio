//! Small linear algebra, written for this crate: 3-vectors, 3x3 matrices,
//! an eigen solver for symmetric matrices, a Cholesky solve and a
//! Levenberg-Marquardt least squares. Everything here works on f64.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A point or a direction in three dimensions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: Vec3 = Vec3 { x: 1.0, y: 1.0, z: 1.0 };
    pub const X: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
    pub const Y: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const Z: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };

    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Vec3 { x, y, z }
    }

    pub fn splat(v: f64) -> Self {
        Vec3 { x: v, y: v, z: v }
    }

    pub fn from_array(a: [f64; 3]) -> Self {
        Vec3::new(a[0], a[1], a[2])
    }

    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn norm2(self) -> f64 {
        self.dot(self)
    }

    pub fn norm(self) -> f64 {
        self.norm2().sqrt()
    }

    pub fn normalize(self) -> Vec3 {
        let n = self.norm();
        if n > 0.0 {
            self / n
        } else {
            Vec3::ZERO
        }
    }

    pub fn distance(self, o: Vec3) -> f64 {
        (self - o).norm()
    }

    pub fn abs(self) -> Vec3 {
        Vec3::new(self.x.abs(), self.y.abs(), self.z.abs())
    }

    pub fn component(self, axis: u8) -> f64 {
        match axis {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Vec3) {
        self.x += o.x;
        self.y += o.y;
        self.z += o.z;
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Vec3) {
        self.x -= o.x;
        self.y -= o.y;
        self.z -= o.z;
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f64) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

impl Mul<Vec3> for f64 {
    type Output = Vec3;
    fn mul(self, v: Vec3) -> Vec3 {
        Vec3::new(v.x * self, v.y * self, v.z * self)
    }
}

impl Div<f64> for Vec3 {
    type Output = Vec3;
    fn div(self, s: f64) -> Vec3 {
        Vec3::new(self.x / s, self.y / s, self.z / s)
    }
}

impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

/// A 3x3 matrix, row major: `m[row * 3 + col]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3 {
    pub m: [f64; 9],
}

impl Default for Mat3 {
    fn default() -> Self {
        Mat3::IDENTITY
    }
}

impl Mat3 {
    pub const IDENTITY: Mat3 = Mat3 { m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] };

    pub fn new(m: [f64; 9]) -> Self {
        Mat3 { m }
    }

    pub fn from_rows(r0: [f64; 3], r1: [f64; 3], r2: [f64; 3]) -> Self {
        Mat3 { m: [r0[0], r0[1], r0[2], r1[0], r1[1], r1[2], r2[0], r2[1], r2[2]] }
    }

    pub fn diagonal(d: Vec3) -> Self {
        Mat3 { m: [d.x, 0.0, 0.0, 0.0, d.y, 0.0, 0.0, 0.0, d.z] }
    }

    pub fn row(&self, r: usize) -> [f64; 3] {
        [self.m[r * 3], self.m[r * 3 + 1], self.m[r * 3 + 2]]
    }

    pub fn mul(&self, o: &Mat3) -> Mat3 {
        let mut out = [0.0f64; 9];
        for r in 0..3 {
            for c in 0..3 {
                let mut s = 0.0;
                for k in 0..3 {
                    s += self.m[r * 3 + k] * o.m[k * 3 + c];
                }
                out[r * 3 + c] = s;
            }
        }
        Mat3 { m: out }
    }

    pub fn mul_vec(&self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.m[0] * v.x + self.m[1] * v.y + self.m[2] * v.z,
            self.m[3] * v.x + self.m[4] * v.y + self.m[5] * v.z,
            self.m[6] * v.x + self.m[7] * v.y + self.m[8] * v.z,
        )
    }

    pub fn transpose(&self) -> Mat3 {
        Mat3::from_rows(
            [self.m[0], self.m[3], self.m[6]],
            [self.m[1], self.m[4], self.m[7]],
            [self.m[2], self.m[5], self.m[8]],
        )
    }

    pub fn det(&self) -> f64 {
        let m = &self.m;
        m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
            + m[2] * (m[3] * m[7] - m[4] * m[6])
    }

    pub fn inverse(&self) -> Option<Mat3> {
        let d = self.det();
        if d.abs() < 1e-300 {
            return None;
        }
        let m = &self.m;
        let inv = 1.0 / d;
        let mut o = [0.0f64; 9];
        o[0] = (m[4] * m[8] - m[5] * m[7]) * inv;
        o[1] = (m[2] * m[7] - m[1] * m[8]) * inv;
        o[2] = (m[1] * m[5] - m[2] * m[4]) * inv;
        o[3] = (m[5] * m[6] - m[3] * m[8]) * inv;
        o[4] = (m[0] * m[8] - m[2] * m[6]) * inv;
        o[5] = (m[2] * m[3] - m[0] * m[5]) * inv;
        o[6] = (m[3] * m[7] - m[4] * m[6]) * inv;
        o[7] = (m[1] * m[6] - m[0] * m[7]) * inv;
        o[8] = (m[0] * m[4] - m[1] * m[3]) * inv;
        Some(Mat3 { m: o })
    }

    /// Rodrigues: rotate by `angle` radians around `axis`.
    pub fn from_axis_angle(axis: Vec3, angle: f64) -> Mat3 {
        let a = axis.normalize();
        let (s, c) = angle.sin_cos();
        let k = Mat3::skew(a);
        Mat3::IDENTITY + k * s + Mat3::mul(&k, &k) * (1.0 - c)
    }

    /// Rotate by a rotation vector (axis times angle).
    pub fn from_rotation_vector(v: Vec3) -> Mat3 {
        let angle = v.norm();
        if angle < 1e-12 {
            Mat3::IDENTITY
        } else {
            Mat3::from_axis_angle(v / angle, angle)
        }
    }

    /// Turn a rotation matrix into a rotation vector (radians).
    pub fn to_rotation_vector(self) -> Vec3 {
        let trace = self.m[0] + self.m[4] + self.m[8];
        let cos = ((trace - 1.0) / 2.0).clamp(-1.0, 1.0);
        let angle = cos.acos();
        let (wx, wy, wz) = (
            (self.m[7] - self.m[5]) * 0.5,
            (self.m[2] - self.m[6]) * 0.5,
            (self.m[3] - self.m[1]) * 0.5,
        );
        if angle < 1e-9 {
            return Vec3::new(wx, wy, wz);
        }
        let k = angle / angle.sin();
        Vec3::new(wx * k, wy * k, wz * k)
    }

    /// Rotation about the up axis.
    pub fn rot_z(angle: f64) -> Mat3 {
        let (s, c) = angle.sin_cos();
        Mat3::from_rows([c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0])
    }

    /// Rotation about the east axis.
    pub fn rot_x(angle: f64) -> Mat3 {
        let (s, c) = angle.sin_cos();
        Mat3::from_rows([1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c])
    }

    pub fn skew(v: Vec3) -> Mat3 {
        Mat3::from_rows([0.0, -v.z, v.y], [v.z, 0.0, -v.x], [-v.y, v.x, 0.0])
    }

    /// Outer product `a b^T`.
    pub fn outer(a: Vec3, b: Vec3) -> Mat3 {
        Mat3::from_rows(
            [a.x * b.x, a.x * b.y, a.x * b.z],
            [a.y * b.x, a.y * b.y, a.y * b.z],
            [a.z * b.x, a.z * b.y, a.z * b.z],
        )
    }

}

impl Add for Mat3 {
    type Output = Mat3;
    fn add(self, o: Mat3) -> Mat3 {
        let mut m = [0.0f64; 9];
        for i in 0..9 {
            m[i] = self.m[i] + o.m[i];
        }
        Mat3 { m }
    }
}

impl Sub for Mat3 {
    type Output = Mat3;
    fn sub(self, o: Mat3) -> Mat3 {
        let mut m = [0.0f64; 9];
        for i in 0..9 {
            m[i] = self.m[i] - o.m[i];
        }
        Mat3 { m }
    }
}

impl Mul<f64> for Mat3 {
    type Output = Mat3;
    fn mul(self, s: f64) -> Mat3 {
        let mut m = [0.0f64; 9];
        for i in 0..9 {
            m[i] = self.m[i] * s;
        }
        Mat3 { m }
    }
}

impl Mul<Mat3> for f64 {
    type Output = Mat3;
    fn mul(self, v: Mat3) -> Mat3 {
        v * self
    }
}

/// Eigenvalues and eigenvectors of a symmetric 3x3 matrix, ascending.
/// `vectors` holds the eigenvectors as columns.
pub fn sym3_eigen(a: &Mat3) -> ([f64; 3], Mat3) {
    let m = [
        [a.m[0], a.m[1], a.m[2]],
        [a.m[3], a.m[4], a.m[5]],
        [a.m[6], a.m[7], a.m[8]],
    ];
    let rows: Vec<Vec<f64>> = m.iter().map(|r| r.to_vec()).collect();
    let (vals, vecs) = jacobi_eigen(&rows);
    let mut v = [0.0f64; 9];
    for c in 0..3 {
        for r in 0..3 {
            v[r * 3 + c] = vecs[r][c];
        }
    }
    ([vals[0], vals[1], vals[2]], Mat3 { m: v })
}

/// Eigen decomposition of a symmetric matrix (Jacobi rotations).
/// Returns the eigenvalues ascending and the eigenvectors as columns.
pub fn jacobi_eigen(input: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = input.len();
    let mut a: Vec<Vec<f64>> = input.to_vec();
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();

    for _ in 0..100 {
        let mut off = 0.0;
        for (i, row) in a.iter().enumerate() {
            for value in row.iter().skip(i + 1) {
                off += value * value;
            }
        }
        if off.sqrt() < 1e-18 {
            break;
        }
        for p in 0..n {
            for q in (p + 1)..n {
                if a[p][q].abs() < 1e-18 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = if theta >= 0.0 {
                    1.0 / (theta + (1.0 + theta * theta).sqrt())
                } else {
                    -1.0 / (-theta + (1.0 + theta * theta).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let akp = row[p];
                    let akq = row[q];
                    row[p] = c * akp - s * akq;
                    row[q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let apk = a[p][k];
                    let aqk = a[q][k];
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let vkp = row[p];
                    let vkq = row[q];
                    row[p] = c * vkp - s * vkq;
                    row[q] = s * vkp + c * vkq;
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..n).collect();
    let vals: Vec<f64> = (0..n).map(|i| a[i][i]).collect();
    order.sort_by(|&i, &j| vals[i].partial_cmp(&vals[j]).unwrap_or(std::cmp::Ordering::Equal));
    let sorted_vals: Vec<f64> = order.iter().map(|&i| vals[i]).collect();
    let mut sorted_vecs = vec![vec![0.0; n]; n];
    for (new_c, &old_c) in order.iter().enumerate() {
        for r in 0..n {
            sorted_vecs[r][new_c] = v[r][old_c];
        }
    }
    (sorted_vals, sorted_vecs)
}

/// Solve a symmetric positive definite system. Returns None when the matrix
/// is not positive definite.
pub fn cholesky_solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = a.len();
    let mut l = vec![vec![0.0f64; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                if sum <= 0.0 {
                    return None;
                }
                l[i][j] = sum.sqrt();
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    let mut y = vec![0.0f64; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i][k] * y[k];
        }
        y[i] = s / l[i][i];
    }
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in (i + 1)..n {
            s -= l[k][i] * x[k];
        }
        x[i] = s / l[i][i];
    }
    Some(x)
}

/// Inverse of a symmetric positive definite matrix.
pub fn cholesky_inverse(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    let mut l = vec![vec![0.0f64; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                if sum <= 0.0 {
                    return None;
                }
                l[i][j] = sum.sqrt();
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    let mut inv = vec![vec![0.0f64; n]; n];
    for (col, column) in inv.iter_mut().enumerate() {
        // the inverse is found one column at a time: solve L y = e_col and
        // then L transpose x = y. The lower factor is not a matrix of its
        // own, so it cannot be handed to the solver as one.
        let mut y = vec![0.0f64; n];
        for i in 0..n {
            let mut s = if i == col { 1.0 } else { 0.0 };
            for k in 0..i {
                s -= l[i][k] * y[k];
            }
            y[i] = s / l[i][i];
        }
        let mut x = vec![0.0f64; n];
        for i in (0..n).rev() {
            let mut s = y[i];
            for k in (i + 1)..n {
                s -= l[k][i] * x[k];
            }
            x[i] = s / l[i][i];
        }
        for (row, value) in column.iter_mut().enumerate() {
            *value = x[row];
        }
    }
    Some(inv)
}

/// Levenberg-Marquardt settings.
#[derive(Clone, Copy, Debug)]
pub struct LmOptions {
    pub max_iterations: usize,
    pub initial_damping: f64,
    pub step_tolerance: f64,
    pub cost_tolerance: f64,
}

impl Default for LmOptions {
    fn default() -> Self {
        LmOptions {
            max_iterations: 100,
            initial_damping: 1e-3,
            step_tolerance: 1e-12,
            cost_tolerance: 1e-16,
        }
    }
}

/// What the least squares run ended with.
#[derive(Clone, Debug)]
pub struct LmOutcome {
    pub params: Vec<f64>,
    pub iterations: usize,
    pub cost: f64,
    pub converged: bool,
    /// Jacobian rows at the solution, so the caller can build the covariance.
    pub jacobian: Vec<Vec<f64>>,
}

/// Least squares of an arbitrary residual function, using numeric derivatives.
pub fn levenberg_marquardt<F>(f: F, x0: &[f64], opts: &LmOptions) -> LmOutcome
where
    F: Fn(&[f64]) -> Vec<f64>,
{
    let mut x = x0.to_vec();
    let mut r = f(&x);
    let mut cost = 0.5 * r.iter().map(|v| v * v).sum::<f64>();
    let mut damping = opts.initial_damping;
    let mut iterations = 0;
    let mut converged = false;

    while iterations < opts.max_iterations {
        iterations += 1;
        let jac = numeric_jacobian(&f, &x, &r);
        let n = x.len();
        let mut ata = vec![vec![0.0f64; n]; n];
        let mut atb = vec![0.0f64; n];
        for (row, res) in jac.iter().zip(r.iter()) {
            for i in 0..n {
                atb[i] += row[i] * res;
                for j in 0..n {
                    ata[i][j] += row[i] * row[j];
                }
            }
        }
        let diag: Vec<f64> = (0..n).map(|i| ata[i][i].max(1e-12)).collect();

        let mut step_tried = 0;
        loop {
            let mut damped = ata.clone();
            for i in 0..n {
                damped[i][i] += damping * diag[i];
            }
            let g: Vec<f64> = atb.iter().map(|v| -v).collect();
            match cholesky_solve(&damped, &g) {
                Some(step) => {
                    let candidate: Vec<f64> = x.iter().zip(step.iter()).map(|(a, b)| a + b).collect();
                    let r_new = f(&candidate);
                    let cost_new = 0.5 * r_new.iter().map(|v| v * v).sum::<f64>();
                    if cost_new.is_finite() && cost_new < cost {
                        let improvement = cost - cost_new;
                        x = candidate;
                        r = r_new;
                        cost = cost_new;
                        damping = (damping / 3.0).max(1e-12);
                        if improvement < opts.cost_tolerance * cost.max(1.0)
                            || step.iter().map(|v| v * v).sum::<f64>().sqrt()
                                < opts.step_tolerance
                        {
                            converged = true;
                        }
                        break;
                    }
                    damping *= 5.0;
                    step_tried += 1;
                    if step_tried > 20 {
                        converged = true;
                        break;
                    }
                }
                None => {
                    damping *= 5.0;
                    step_tried += 1;
                    if step_tried > 20 {
                        converged = true;
                        break;
                    }
                }
            }
        }
        if converged {
            break;
        }
    }

    let jac = numeric_jacobian(&f, &x, &r);
    LmOutcome { params: x, iterations, cost, converged, jacobian: jac }
}

/// Jacobian by central differences, used where the analytic one is not worth it.
pub fn numeric_jacobian<F>(f: &F, x: &[f64], r: &[f64]) -> Vec<Vec<f64>>
where
    F: Fn(&[f64]) -> Vec<f64>,
{
    let n = x.len();
    let mut jac = vec![vec![0.0f64; n]; r.len()];
    for i in 0..n {
        let h = 1e-6 * x[i].abs().max(1.0);
        let mut xp = x.to_vec();
        let mut xm = x.to_vec();
        xp[i] += h;
        xm[i] -= h;
        let rp = f(&xp);
        let rm = f(&xm);
        for k in 0..r.len() {
            jac[k][i] = (rp[k] - rm[k]) / (2.0 * h);
        }
    }
    jac
}

/// Mean and spread of a set of numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub mean: f64,
    pub spread: f64,
    pub min: f64,
    pub max: f64,
    pub rms: f64,
}

impl Stats {
    /// Mean, spread (standard deviation) and range of the values.
    pub fn of(values: &[f64]) -> Stats {
        if values.is_empty() {
            return Stats::default();
        }
        let n = values.len() as f64;
        let mean = values.iter().sum::<f64>() / n;
        let var = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / n;
        let rms = (values.iter().map(|v| v * v).sum::<f64>() / n).sqrt();
        Stats {
            count: values.len(),
            mean,
            spread: var.sqrt(),
            min: values.iter().cloned().fold(f64::INFINITY, f64::min),
            max: values.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            rms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inverse of a matrix must turn the matrix back into the identity.
    #[test]
    fn the_inverse_turns_the_matrix_back() {
        let a = vec![
            vec![4.0, 2.0, 1.0],
            vec![2.0, 3.0, 0.5],
            vec![1.0, 0.5, 2.0],
        ];
        let inv = cholesky_inverse(&a).expect("the matrix is positive definite");
        for (i, row) in a.iter().enumerate() {
            for (j, column) in inv.iter().enumerate() {
                let mut v = 0.0;
                for (k, value) in row.iter().enumerate() {
                    v += value * column[k];
                }
                if i == j {
                    assert!((v - 1.0).abs() < 1e-9, "the product is {v}");
                } else {
                    assert!(v.abs() < 1e-9, "the product is {v}");
                }
            }
        }
    }

    /// A matrix that is not positive definite has no inverse.
    #[test]
    fn a_matrix_that_is_not_positive_definite_has_no_inverse() {
        let a = vec![vec![1.0, 2.0], vec![2.0, 1.0]];
        assert!(cholesky_inverse(&a).is_none());
    }

    /// The solver must give the answer the matrix gives.
    #[test]
    fn the_solver_gives_the_answer() {
        let a = vec![vec![4.0, 2.0], vec![2.0, 3.0]];
        let b = vec![10.0, 12.0];
        let x = cholesky_solve(&a, &b).expect("the matrix is positive definite");
        assert!((x[0] - 0.75).abs() < 1e-9, "the answer is {x:?}");
        assert!((x[1] - 3.5).abs() < 1e-9, "the answer is {x:?}");
    }
}
