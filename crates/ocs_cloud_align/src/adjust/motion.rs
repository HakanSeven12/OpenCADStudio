//! A rigid move of the world, and how well such a move is known.
//!
//! Everything here is in coordinates near zero: the caller takes a common
//! base off first, so that nothing is lost in large map coordinates.

use crate::math::{Mat3, Vec3};

/// A turn about zero and then a shift: `p` goes to `turn * p + shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub turn: Mat3,
    pub shift: Vec3,
}

impl Motion {
    pub const NONE: Motion = Motion { turn: Mat3::IDENTITY, shift: Vec3::ZERO };

    /// The move that turns about `centre` by a rotation vector and then
    /// shifts.
    pub fn about(centre: Vec3, shift: Vec3, turn: Vec3) -> Motion {
        let turn = Mat3::from_rotation_vector(turn);
        Motion { turn, shift: centre + shift - turn.mul_vec(centre) }
    }

    pub fn apply(&self, p: Vec3) -> Vec3 {
        self.turn.mul_vec(p) + self.shift
    }

    /// This move after `first`.
    pub fn after(&self, first: &Motion) -> Motion {
        Motion { turn: self.turn.mul(&first.turn), shift: self.apply(first.shift) }
    }

    pub fn inverse(&self) -> Motion {
        let turn = self.turn.transpose();
        Motion { turn, shift: -turn.mul_vec(self.shift) }
    }

    /// How far the move takes `centre`, and how it turns, as a rotation
    /// vector.
    pub fn at(&self, centre: Vec3) -> (Vec3, Vec3) {
        (self.apply(centre) - centre, self.turn.to_rotation_vector())
    }

    /// How far the move takes points spread round `centre` as far as
    /// `reach`: the root of the mean square.
    pub fn apart(&self, centre: Vec3, reach: f64) -> f64 {
        let (shift, turn) = self.at(centre);
        (shift.norm2() + (turn.norm() * reach).powi(2)).sqrt()
    }
}

/// The covariance of a move: the shift of a point in metres, then the turn
/// about east, north and up in radians.
pub type Cov6 = [[f64; 6]; 6];

pub const NO_COV: Cov6 = [[0.0; 6]; 6];

/// The covariance at another point: `by` is the way from the old point to the
/// new one. The shift of the new point holds the turn times that way.
pub fn carried(cov: &Cov6, by: Vec3) -> Cov6 {
    // shift' = shift + turn x by
    let mut j = NO_COV;
    for (i, row) in j.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let k = Mat3::skew(by) * -1.0;
    for (r, row) in j.iter_mut().enumerate().take(3) {
        row[3..].copy_from_slice(&k.m[r * 3..r * 3 + 3]);
    }
    let mut half = NO_COV;
    let mut out = NO_COV;
    for r in 0..6 {
        for c in 0..6 {
            half[r][c] = (0..6).map(|m| j[r][m] * cov[m][c]).sum();
        }
    }
    for r in 0..6 {
        for c in 0..6 {
            out[r][c] = (0..6).map(|m| half[r][m] * j[c][m]).sum();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_and_its_inverse_come_to_nothing() {
        let m = Motion::about(Vec3::new(30.0, -12.0, 4.0), Vec3::new(0.3, -0.2, 0.05), Vec3::new(0.01, -0.02, 0.4));
        let p = Vec3::new(41.0, 7.0, -3.0);
        assert!((m.inverse().after(&m).apply(p) - p).norm() < 1e-12);
        let (shift, turn) = m.at(Vec3::new(30.0, -12.0, 4.0));
        assert!((shift - Vec3::new(0.3, -0.2, 0.05)).norm() < 1e-12);
        assert!((turn - Vec3::new(0.01, -0.02, 0.4)).norm() < 1e-12);
    }

    /// A heading known to 1 mrad puts a point 20 m to the east 20 mm out to
    /// the north.
    #[test]
    fn a_turn_is_felt_further_away() {
        let mut cov = NO_COV;
        cov[5][5] = 1e-6;
        let far = carried(&cov, Vec3::new(20.0, 0.0, 0.0));
        assert!((far[1][1].sqrt() - 0.020).abs() < 1e-12, "{far:?}");
        assert!(far[0][0].abs() < 1e-18 && far[2][2].abs() < 1e-18);
        assert!((far[1][5] - 20e-6).abs() < 1e-15);
    }
}
