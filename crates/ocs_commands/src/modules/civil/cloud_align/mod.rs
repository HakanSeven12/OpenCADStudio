//! Fitting a point cloud onto clouds of the drawing that are already placed:
//! what the Align Point Cloud window works with. The fit itself is the crate
//! `ocs_cloud_align`, which works in metres; everything here that comes from
//! the drawing or goes back to it is in drawing units.

pub mod pick;
pub mod run;
pub mod settings;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_scans;
#[cfg(test)]
mod tests;

use glam::DVec3;
use ocs_cloud_align::cloud::Pose;
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::points_fit::{self, LevelMode, PointPair, RoughOptions, ScaleMode};
use ocs_cloud_align::ErrorKind;

/// A new place for a cloud: turned about `from`, its plan scaled, and `from`
/// taken to `to`. Heights are never scaled. All in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub rotation: Mat3,
    /// East and north only.
    pub scale: f64,
    pub from: DVec3,
    pub to: DVec3,
}

pub(crate) fn vec3(v: DVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn dvec3(v: Vec3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

impl Placement {
    /// The place a fit gives a cloud whose coordinates hang from `origin`.
    pub fn of(pose: &Pose, scale: f64, origin: Vec3) -> Self {
        Self { rotation: pose.rotation, scale, from: dvec3(origin), to: dvec3(pose.shift) }
    }

    /// The same place for a fit that turns about another `origin`.
    pub fn pose_about(&self, origin: Vec3) -> Pose {
        Pose { rotation: self.rotation, shift: vec3(self.point(dvec3(origin))) }
    }

    /// Where a direction of the cloud goes, with its length.
    pub fn direction(&self, d: DVec3) -> DVec3 {
        let turned = self.rotation.mul_vec(vec3(d));
        DVec3::new(turned.x * self.scale, turned.y * self.scale, turned.z)
    }

    /// Where a point of the cloud goes, in metres.
    pub fn point(&self, p: DVec3) -> DVec3 {
        self.to + self.direction(p - self.from)
    }

    /// Where a point goes in a drawing whose unit is `metres` long.
    pub fn drawing_point(&self, p: DVec3, metres: f64) -> DVec3 {
        self.point(p * metres) / metres
    }

    /// The same as a transform of the drawing.
    pub fn transform(&self, metres: f64) -> document::types::Transform {
        let mut m = document::types::Matrix4::identity();
        for (k, axis) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().enumerate() {
            let column = self.direction(axis).to_array();
            for (row, value) in column.into_iter().enumerate() {
                m.m[row][k] = value;
            }
        }
        let shift = self.drawing_point(DVec3::ZERO, metres).to_array();
        for (row, value) in shift.into_iter().enumerate() {
            m.m[row][3] = value;
        }
        document::types::Transform::from_matrix(m)
    }
}

/// One picked pair, in drawing units: the same spot on a fixed cloud and on
/// the cloud to move. One of them can still be missing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pair {
    pub fixed: Option<DVec3>,
    pub moving: Option<DVec3>,
}

/// The rough start from the pairs.
#[derive(Clone, Debug)]
pub struct Start {
    pub place: Placement,
    /// How far each pair misses, in drawing units, in the order of the pairs;
    /// none for a pair that is not whole.
    pub misses: Vec<Option<f64>>,
}

/// Why the pairs give no start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStart {
    /// Fewer than two whole pairs.
    TooFew,
    /// The points are on one spot, or on a line where that is not enough.
    TooClose,
    /// A number that cannot be used, such as a scale of zero.
    Wrong,
}

/// How many median misses a pair may differ from the others before the crate
/// names it; the window shows every miss, so nothing hangs on it.
const ODD_ONE_OUT: f64 = 3.0;

/// The start the whole pairs give, with the plan scale held. With two pairs
/// the cloud stays level, whatever `level_held` says: two points cannot tell
/// how it leans.
pub fn start(pairs: &[Pair], scale: f64, level_held: bool, metres: f64) -> Result<Start, NoStart> {
    let whole: Vec<(usize, PointPair)> = pairs
        .iter()
        .enumerate()
        .filter_map(|(k, pair)| Some((k, PointPair::new(vec3(pair.moving? * metres), vec3(pair.fixed? * metres)))))
        .collect();
    if whole.len() < 2 {
        return Err(NoStart::TooFew);
    }
    if !(scale.is_finite() && scale > 0.0) {
        return Err(NoStart::Wrong);
    }
    let origin = whole[0].1.source;
    let options = RoughOptions {
        scale: ScaleMode::Held(scale),
        level: if level_held || whole.len() < 3 { LevelMode::Held } else { LevelMode::Free },
        heading: None,
        source_origin: origin,
        excluded: Vec::new(),
        outlier_sigma: ODD_ONE_OUT,
    };
    let points: Vec<PointPair> = whole.iter().map(|(_, pair)| *pair).collect();
    let fit = points_fit::fit(&points, &options).map_err(|e| match e.kind {
        ErrorKind::NotEnoughData => NoStart::TooFew,
        ErrorKind::Degenerate => NoStart::TooClose,
        ErrorKind::InvalidInput => NoStart::Wrong,
    })?;
    let mut misses = vec![None; pairs.len()];
    for (result, (k, _)) in fit.pairs.iter().zip(&whole) {
        misses[*k] = Some(result.miss / metres);
    }
    Ok(Start { place: Placement::of(&fit.pose, fit.scale, origin), misses })
}

/// Where the plan scale comes from. It is held in the fit, never solved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleFrom {
    /// The combined factor at the place the picks put the cloud.
    Position,
    Typed,
    /// 1: the cloud needs no scaling.
    AsItIs,
}

/// Why a scale is proposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleWhy {
    /// The cloud was scaled before: scaling it again would be twice.
    ScaledBefore,
    /// The clouds it goes onto are at true size.
    FixedAtTrueSize,
    /// The drawing has a coordinate system that gives the factor.
    System,
    /// No coordinate system: the factor has to be typed.
    NoSystem,
}

/// What the window proposes for the scale, and why. `scaled_before` is
/// whether the cloud to move carries a factor already, `fixed_true_size`
/// whether one of the fixed clouds is not at the scale of the grid.
pub fn propose_scale(scaled_before: bool, fixed_true_size: bool, system: bool) -> (ScaleFrom, ScaleWhy) {
    if scaled_before {
        (ScaleFrom::AsItIs, ScaleWhy::ScaledBefore)
    } else if fixed_true_size {
        (ScaleFrom::AsItIs, ScaleWhy::FixedAtTrueSize)
    } else if system {
        (ScaleFrom::Position, ScaleWhy::System)
    } else {
        (ScaleFrom::Typed, ScaleWhy::NoSystem)
    }
}

/// Which way the slice of the third view cuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliceKind {
    /// Level, at a height.
    #[default]
    Plan,
    /// Upright, along the bearing.
    Along,
    /// Upright, square to the bearing.
    Across,
}

/// A slice through the fixed and the moved clouds, in drawing units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub kind: SliceKind,
    /// The height of a level slice; for an upright one how far it is moved
    /// from `through`, to the right of its line.
    pub at: f64,
    pub thick: f64,
    /// Radians from north towards east, for the upright slices.
    pub bearing: f64,
    pub through: DVec3,
}

impl Slice {
    /// The direction the slice is looked at from.
    pub fn eye(&self) -> DVec3 {
        let turn = match self.kind {
            SliceKind::Plan => return DVec3::Z,
            SliceKind::Along => self.bearing,
            SliceKind::Across => self.bearing + std::f64::consts::FRAC_PI_2,
        };
        // to the right of the line
        DVec3::new(turn.cos(), -turn.sin(), 0.0)
    }

    /// The two planes that keep what is between them: `[x, y, z, d]`, a point
    /// is kept where `x·e + y·n + z·h + d` is not below 0.
    pub fn planes(&self) -> [[f64; 4]; 2] {
        let normal = self.eye();
        let middle = match self.kind {
            SliceKind::Plan => self.at,
            _ => normal.dot(self.through) + self.at,
        };
        let half = self.thick / 2.0;
        [
            [normal.x, normal.y, normal.z, half - middle],
            [-normal.x, -normal.y, -normal.z, half + middle],
        ]
    }
}
