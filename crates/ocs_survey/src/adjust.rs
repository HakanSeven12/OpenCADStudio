//! Least squares adjustment of survey networks (#4613 stage 3), in the
//! manner of Trimble Business Center's network adjustment.
//!
//! A parametric (Gauss–Markov) adjustment: every observation is written as
//! a function of the unknown coordinates (and of one orientation unknown
//! per set of directions); the functions are linearised at the current
//! coordinates and the normal equations solved, again and again until the
//! corrections vanish. Weights come from each observation's standard error,
//! with the centring errors of instrument and target added the textbook way
//! (Ghilani, C. D., Adjustment Computations, 6th ed., 2017, ch. 6–7).
//!
//! The network is on a grid (MGA, a local grid) with elevations: easting,
//! northing and elevation are the unknowns. Total station distances and
//! zenith angles carry the factor that takes a ground distance to the grid
//! (worked out when the observations are reduced, see [`build`]); GNSS
//! vectors are compared in earth-centred coordinates, through the
//! projection and the geoid separation of their points.
//!
//! An adjustment is horizontal (2D), vertical (1D, heights only) or full
//! (3D). Points are held fixed, held with given standard deviations, or
//! free. With no point held the network is adjusted minimally constrained,
//! as a free network: the datum is fixed by inner constraints, so the
//! coordinates move as little as possible from where they started.
//!
//! The results: adjusted coordinates with standard deviations and 95%
//! error ellipses; residuals, redundancy numbers and standardized residuals
//! with outliers flagged by Pope's tau criterion; degrees of freedom, the
//! reference factor (a posteriori standard deviation of unit weight) and
//! the chi-square test of the variance factor. [`report`] writes them out.
//!
//! Pure logic, no drawing.

pub mod build;
pub mod report;
pub mod stats;

#[cfg(test)]
mod tests;

use crate::geodesy::{enu_axes, TransverseMercator, GRS80};
use nalgebra::{DMatrix, DVector};
use std::collections::HashMap;
use std::f64::consts::PI;

/// Which coordinates an adjustment solves for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    /// Easting and northing; elevations are taken as they are.
    Horizontal,
    /// Elevations only; positions are taken as they are.
    Vertical,
    /// Easting, northing and elevation together.
    Full,
}

impl Dimension {
    fn has_horizontal(self) -> bool {
        self != Dimension::Vertical
    }
    fn has_vertical(self) -> bool {
        self != Dimension::Horizontal
    }
    /// A short English name, for reports.
    pub fn label(self) -> &'static str {
        match self {
            Dimension::Horizontal => "2D (horizontal)",
            Dimension::Vertical => "1D (vertical)",
            Dimension::Full => "3D",
        }
    }
}

/// How a point's position (or elevation) is held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    /// Adjusted freely.
    Free,
    /// Held exactly where it is.
    Fixed,
    /// Held with this standard deviation (metres): a control point whose
    /// coordinates are themselves known only so well.
    Weighted(f64),
}

/// A point of the network, with its starting (approximate) coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkPoint {
    pub name: String,
    pub east: f64,
    pub north: f64,
    pub elevation: f64,
    /// Ellipsoidal height minus elevation (the geoid separation N), for
    /// GNSS vectors.
    pub separation: f64,
    pub horizontal: Hold,
    pub vertical: Hold,
    /// For a free network: whether the point takes part in the inner
    /// constraints. When no point does, all free points take part.
    pub datum: bool,
}

impl NetworkPoint {
    /// A free point at the given approximate coordinates.
    pub fn new(name: &str, east: f64, north: f64, elevation: f64) -> Self {
        Self {
            name: name.to_string(),
            east,
            north,
            elevation,
            separation: 0.0,
            horizontal: Hold::Free,
            vertical: Hold::Free,
            datum: false,
        }
    }

    /// Held fixed horizontally and vertically.
    pub fn fixed(mut self) -> Self {
        self.horizontal = Hold::Fixed;
        self.vertical = Hold::Fixed;
        self
    }
}

/// Centring and height-measuring errors of a setup (standard deviations,
/// metres): they add to an observation's own error, more so on short lines.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Centring {
    /// The instrument (or GNSS base) over its mark.
    pub instrument: f64,
    /// The target (prism pole, GNSS rover) over its mark.
    pub target: f64,
    /// The measured instrument and target heights, together.
    pub height: f64,
}

/// What an observation measured. Angles in radians, lengths in metres.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A horizontal circle reading from `from` to `to`, one of the set
    /// `set` (one setup's readings share an orientation unknown).
    Direction { set: String, value: f64 },
    /// A horizontal angle at `from`, turned clockwise from `backsight` to
    /// `to`.
    Angle { backsight: String, value: f64 },
    /// A horizontal distance on the grid.
    Distance { value: f64 },
    /// A slope distance from the instrument at `from` to the target at
    /// `to` on the ground; `grid_factor` takes a ground horizontal distance
    /// to the grid (line scale factor × sea-level factor × setup scale).
    SlopeDistance {
        value: f64,
        instrument_height: f64,
        target_height: f64,
        grid_factor: f64,
    },
    /// A zenith angle (0 straight up, π/2 level), with the same heights and
    /// grid factor as a slope distance.
    Zenith {
        value: f64,
        instrument_height: f64,
        target_height: f64,
        grid_factor: f64,
    },
    /// A levelled height difference, elevation of `to` minus `from`.
    HeightDifference { value: f64 },
    /// A grid azimuth from `from` to `to`: a known bearing, or the bearing
    /// held in a minimally constrained adjustment (one point and one
    /// azimuth held, as Trimble Business Center does it).
    Azimuth { value: f64 },
    /// A GNSS vector from mark `from` to mark `to` (antenna heights already
    /// taken off), earth-centred X, Y, Z differences, with its covariance
    /// (xx, xy, xz, yy, yz, zz; m²).
    Vector {
        delta: [f64; 3],
        covariance: [f64; 6],
    },
}

impl Kind {
    /// A short English name, for reports.
    pub fn label(&self) -> &'static str {
        match self {
            Kind::Direction { .. } => "Direction",
            Kind::Angle { .. } => "Angle",
            Kind::Distance { .. } => "Distance",
            Kind::SlopeDistance { .. } => "Slope distance",
            Kind::Zenith { .. } => "Zenith angle",
            Kind::HeightDifference { .. } => "Height difference",
            Kind::Azimuth { .. } => "Azimuth",
            Kind::Vector { .. } => "GNSS vector",
        }
    }
}

/// One observation of the network.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub from: String,
    pub to: String,
    pub kind: Kind,
    /// The standard error of the measurement itself (radians or metres);
    /// a GNSS vector has its covariance instead.
    pub sd: f64,
    pub centring: Centring,
    /// The controller record it came from, so the shot can be found.
    pub record: Option<String>,
    /// The field file the record is in, when the network joins several.
    pub file: Option<String>,
}

/// A network to adjust: its points and what was measured between them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Network {
    pub points: Vec<NetworkPoint>,
    pub observations: Vec<Observation>,
}

/// How to adjust.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub dimension: Dimension,
    /// The grid's projection; needed for GNSS vectors.
    pub projection: Option<TransverseMercator>,
    /// The earth's radius for curvature in zenith angles and slope
    /// distances (`None`: a flat local network).
    pub earth_radius: Option<f64>,
    /// The refraction coefficient (0.13 is usual).
    pub refraction: f64,
    /// The confidence level of the chi-square test and the error ellipses
    /// (0.95).
    pub confidence: f64,
    /// The significance level of the tau test for outliers, shared out
    /// among the observations tested (0.01: TBC's, which gives its
    /// reports' critical tau values).
    pub tau_significance: f64,
    /// Scale the standard deviations of the results by the reference
    /// factor (the a posteriori standard deviation of unit weight).
    pub scale_by_reference_factor: bool,
    pub max_iterations: usize,
    /// Iterations stop when no coordinate moves by more than this (m).
    pub tolerance: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dimension: Dimension::Full,
            projection: None,
            earth_radius: None,
            refraction: 0.13,
            confidence: 0.95,
            tau_significance: 0.01,
            scale_by_reference_factor: true,
            max_iterations: 20,
            tolerance: 1e-5,
        }
    }
}

/// Why a network could not be adjusted.
#[derive(Debug, Clone, PartialEq)]
pub enum AdjustError {
    /// An observation names a point the network does not have.
    UnknownPoint { observation: usize, point: String },
    /// GNSS vectors need the grid's projection.
    NoProjection,
    /// An observation's standard error (or covariance) is not positive.
    BadWeight { observation: usize },
    /// A weighted control point's standard deviation is not positive.
    BadControl { point: String },
    /// Nothing to adjust in this dimension.
    NothingToAdjust,
    /// The observations do not fix these points (not connected, or no
    /// orientation, or no scale) and points are held, so a free network
    /// solution would not be right either.
    NotDetermined { points: Vec<String> },
}

impl std::fmt::Display for AdjustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdjustError::UnknownPoint { observation, point } => {
                write!(
                    f,
                    "observation {} names an unknown point {point}",
                    observation + 1
                )
            }
            AdjustError::NoProjection => {
                write!(f, "GNSS vectors need the job's map projection")
            }
            AdjustError::BadWeight { observation } => write!(
                f,
                "observation {} has no usable standard error",
                observation + 1
            ),
            AdjustError::BadControl { point } => {
                write!(
                    f,
                    "control point {point} is held with no usable standard deviation"
                )
            }
            AdjustError::NothingToAdjust => write!(f, "nothing to adjust"),
            AdjustError::NotDetermined { points } => {
                write!(f, "the observations do not determine {}", points.join(", "))
            }
        }
    }
}

impl std::error::Error for AdjustError {}

/// A 95% (or other confidence) error ellipse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    pub semi_major: f64,
    pub semi_minor: f64,
    /// Azimuth of the major axis (radians, clockwise from grid north,
    /// 0 to π).
    pub azimuth: f64,
}

/// An adjusted point.
#[derive(Debug, Clone, PartialEq)]
pub struct AdjustedPoint {
    pub name: String,
    pub east: f64,
    pub north: f64,
    pub elevation: f64,
    /// How far the adjustment moved it from its starting coordinates.
    pub d_east: f64,
    pub d_north: f64,
    pub d_elevation: f64,
    /// Standard deviations (one sigma); `None` where the coordinate was not
    /// adjusted (held fixed, or not in this dimension).
    pub sd_east: Option<f64>,
    pub sd_north: Option<f64>,
    pub sd_elevation: Option<f64>,
    /// The horizontal error ellipse at the confidence level.
    pub ellipse: Option<Ellipse>,
    /// The elevation error at the confidence level.
    pub height_error: Option<f64>,
    pub horizontal: Hold,
    pub vertical: Hold,
}

/// Where a result row comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Observation `index` of the network; `component` 0, or 0–2 (east,
    /// north, up at its start point) for a GNSS vector.
    Observation { index: usize, component: usize },
    /// The given coordinate of a weighted control point (component 0 east,
    /// 1 north, 2 elevation).
    Control { point: usize, component: usize },
}

/// An observation after the adjustment.
#[derive(Debug, Clone, PartialEq)]
pub struct ObservationResult {
    pub source: Source,
    /// Whether the values are angles (radians).
    pub angular: bool,
    pub observed: f64,
    pub adjusted: f64,
    /// Adjusted minus observed.
    pub residual: f64,
    /// The a priori standard deviation (centring included).
    pub sd: f64,
    /// The standard deviation of the adjusted value.
    pub sd_adjusted: f64,
    /// The redundancy number (0: nothing checks it, 1: fully checked).
    pub redundancy: f64,
    /// The residual divided by its standard deviation (a priori), and by
    /// the reference factor too (the tau statistic). `None` for an
    /// observation nothing checks.
    pub standardized: Option<f64>,
    pub tau: Option<f64>,
    /// Flagged as a probable blunder: its tau statistic exceeds the tau
    /// criterion (and its residual exceeds its own standard deviation).
    pub flagged: bool,
}

/// An orientation unknown of a set of directions.
#[derive(Debug, Clone, PartialEq)]
pub struct Orientation {
    pub set: String,
    pub station: String,
    /// Grid azimuth of the circle's zero (radians).
    pub value: f64,
    pub sd: f64,
}

/// The result of the chi-square test on the variance factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChiSquare {
    pub lower: f64,
    pub upper: f64,
    pub passed: bool,
}

/// The statistics of one kind of observation (TBC's "observation
/// statistics"): how much it is checked and how well it fits.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupStatistics {
    /// The kind's name ([`Kind::label`], or "Control" for weighted control
    /// coordinates).
    pub label: &'static str,
    pub count: usize,
    /// The sum of the redundancy numbers.
    pub redundancy: f64,
    /// √(vᵀPv / redundancy) of this kind alone: above 1, its standard
    /// errors are too optimistic; below 1, too pessimistic.
    pub reference_factor: Option<f64>,
}

/// How the datum was fixed.
#[derive(Debug, Clone, PartialEq)]
pub enum Datum {
    /// By held points.
    Constrained,
    /// Minimally constrained: a free network with inner constraints
    /// removing this many degrees of freedom (translations, rotation,
    /// scale).
    Free { defect: usize },
}

/// A finished adjustment.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    pub dimension: Dimension,
    pub datum: Datum,
    pub points: Vec<AdjustedPoint>,
    pub orientations: Vec<Orientation>,
    pub observations: Vec<ObservationResult>,
    /// Statistics by kind of observation.
    pub groups: Vec<GroupStatistics>,
    pub iterations: usize,
    pub converged: bool,
    /// Observations (counting each vector component) and unknowns.
    pub equations: usize,
    pub unknowns: usize,
    pub dof: usize,
    /// The weighted sum of squared residuals vᵀPv.
    pub vtpv: f64,
    /// √(vᵀPv / dof): 1 when the observations are as good as their
    /// standard errors say.
    pub reference_factor: f64,
    pub chi_square: Option<ChiSquare>,
    pub tau_critical: Option<f64>,
    pub confidence: f64,
    /// Whether result standard deviations were scaled by the reference
    /// factor.
    pub scaled: bool,
}

impl Adjustment {
    /// The observations flagged as probable blunders.
    pub fn flagged(&self) -> impl Iterator<Item = &ObservationResult> {
        self.observations.iter().filter(|o| o.flagged)
    }

    /// The adjusted point called `name`.
    pub fn point(&self, name: &str) -> Option<&AdjustedPoint> {
        self.points.iter().find(|p| p.name == name)
    }
}

/// Wrap an angle to (-π, π].
fn wrap(a: f64) -> f64 {
    let a = (a + PI).rem_euclid(2.0 * PI) - PI;
    if a <= -PI {
        a + 2.0 * PI
    } else {
        a
    }
}

/// The equations of one observation, prepared for the iterations.
#[derive(Debug, Clone)]
enum Model {
    Direction {
        set: usize,
    },
    Angle {
        back: usize,
    },
    Distance,
    Slope {
        hi: f64,
        ht: f64,
        factor: f64,
    },
    Zenith {
        hi: f64,
        ht: f64,
        factor: f64,
    },
    Height,
    Azimuth,
    /// A vector in east, north, up at its start point (rotation `rot`
    /// from earth-centred), components `comps`.
    Vector {
        rot: [[f64; 3]; 3],
        comps: Vec<usize>,
    },
    /// A weighted control coordinate of point `from`.
    Control {
        comp: usize,
    },
}

impl Model {
    fn angular(&self) -> bool {
        matches!(
            self,
            Model::Direction { .. } | Model::Angle { .. } | Model::Zenith { .. } | Model::Azimuth
        )
    }
}

#[derive(Debug, Clone)]
struct Prep {
    source: Option<usize>,
    model: Model,
    from: usize,
    to: usize,
    observed: Vec<f64>,
    cov: DMatrix<f64>,
}

/// Everything the equations need besides the unknowns.
struct Frame<'a> {
    points: &'a [NetworkPoint],
    projection: Option<TransverseMercator>,
    curvature: f64,
}

impl Frame<'_> {
    fn ecef(&self, p: usize, c: [f64; 3]) -> [f64; 3] {
        let tm = self.projection.expect("checked before");
        let (lat, lon) = tm.inverse(c[0], c[1]);
        GRS80.to_ecef(lat, lon, c[2] + self.points[p].separation)
    }

    /// The values the observation would have with points at `pt(i)` and
    /// orientations `orient`.
    fn eval(&self, prep: &Prep, pt: &dyn Fn(usize) -> [f64; 3], orient: &[f64]) -> Vec<f64> {
        let (a, b) = (pt(prep.from), pt(prep.to));
        let (de, dn) = (b[0] - a[0], b[1] - a[1]);
        let azimuth = de.atan2(dn);
        let trig = |hi: f64, ht: f64, factor: f64| {
            let level = de.hypot(dn) / factor;
            let rise = b[2] + ht - a[2] - hi - self.curvature * level * level;
            (level, rise)
        };
        match &prep.model {
            Model::Direction { set } => vec![azimuth - orient[*set]],
            Model::Angle { back } => {
                let c = pt(*back);
                vec![azimuth - (c[0] - a[0]).atan2(c[1] - a[1])]
            }
            Model::Distance => vec![de.hypot(dn)],
            Model::Slope { hi, ht, factor } => {
                let (level, rise) = trig(*hi, *ht, *factor);
                vec![level.hypot(rise)]
            }
            Model::Zenith { hi, ht, factor } => {
                let (level, rise) = trig(*hi, *ht, *factor);
                vec![level.atan2(rise)]
            }
            Model::Height => vec![b[2] - a[2]],
            Model::Azimuth => vec![azimuth],
            Model::Vector { rot, comps } => {
                let (xa, xb) = (self.ecef(prep.from, a), self.ecef(prep.to, b));
                let d = [xb[0] - xa[0], xb[1] - xa[1], xb[2] - xa[2]];
                comps
                    .iter()
                    .map(|&k| rot[k][0] * d[0] + rot[k][1] * d[1] + rot[k][2] * d[2])
                    .collect()
            }
            Model::Control { comp } => vec![a[*comp]],
        }
    }
}

/// The equation rows of one observation, linearised.
struct Linear {
    /// Unknowns involved, and the partial derivatives (rows × unknowns).
    params: Vec<usize>,
    a: DMatrix<f64>,
    /// Observed minus computed.
    misclosure: DVector<f64>,
}

/// Adjust `network` by least squares.
pub fn adjust(network: &Network, settings: &Settings) -> Result<Adjustment, AdjustError> {
    let dim = settings.dimension;
    let points = &network.points;
    let index: HashMap<&str, usize> = points
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let find = |obs: usize, name: &str| {
        index
            .get(name)
            .copied()
            .ok_or_else(|| AdjustError::UnknownPoint {
                observation: obs,
                point: name.to_string(),
            })
    };

    // The unknowns: point coordinates, then orientations.
    let mut param: Vec<[Option<usize>; 3]> = vec![[None; 3]; points.len()];
    let mut unknowns = 0;
    for (p, slots) in points.iter().zip(param.iter_mut()) {
        for (c, slot) in slots.iter_mut().enumerate() {
            let (adjusted, hold) = if c < 2 {
                (dim.has_horizontal(), p.horizontal)
            } else {
                (dim.has_vertical(), p.vertical)
            };
            if adjusted && hold != Hold::Fixed {
                *slot = Some(unknowns);
                unknowns += 1;
            }
        }
    }
    if unknowns == 0 {
        return Err(AdjustError::NothingToAdjust);
    }
    let start: Vec<[f64; 3]> = points
        .iter()
        .map(|p| [p.east, p.north, p.elevation])
        .collect();
    let frame = Frame {
        points,
        projection: settings.projection,
        curvature: settings
            .earth_radius
            .map_or(0.0, |r| (1.0 - settings.refraction) / (2.0 * r)),
    };

    // Prepare the observations this dimension uses.
    let mut sets: Vec<(String, usize)> = Vec::new();
    let mut preps: Vec<Prep> = Vec::new();
    for (k, o) in network.observations.iter().enumerate() {
        let from = find(k, &o.from)?;
        let to = find(k, &o.to)?;
        let (a, b) = (start[from], start[to]);
        let horizontal = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
        let c = o.centring;
        let centring2 = c.instrument.powi(2) + c.target.powi(2);
        let scalar = |model: Model, value: f64, var: f64| -> Result<Prep, AdjustError> {
            if var.is_nan() || var <= 0.0 || var.is_infinite() {
                return Err(AdjustError::BadWeight { observation: k });
            }
            Ok(Prep {
                source: Some(k),
                model,
                from,
                to,
                observed: vec![value],
                cov: DMatrix::from_element(1, 1, var),
            })
        };
        let sd2 = o.sd * o.sd;
        let prep = match &o.kind {
            Kind::Direction { set, value } if dim.has_horizontal() => {
                let s = match sets.iter().position(|(n, _)| n == set) {
                    Some(s) => s,
                    None => {
                        sets.push((set.clone(), from));
                        sets.len() - 1
                    }
                };
                scalar(
                    Model::Direction { set: s },
                    *value,
                    sd2 + centring2 / (horizontal * horizontal),
                )?
            }
            Kind::Angle { backsight, value } if dim.has_horizontal() => {
                let back = find(k, backsight)?;
                let cb = start[back];
                let d1 = (cb[0] - a[0]).hypot(cb[1] - a[1]).max(1e-3);
                let d3 = (cb[0] - b[0]).hypot(cb[1] - b[1]);
                let var = sd2
                    + c.target.powi(2) * (1.0 / (d1 * d1) + 1.0 / (horizontal * horizontal))
                    + c.instrument.powi(2) * d3 * d3 / (d1 * d1 * horizontal * horizontal);
                scalar(Model::Angle { back }, *value, var)?
            }
            Kind::Distance { value } if dim.has_horizontal() => {
                scalar(Model::Distance, *value, sd2 + centring2)?
            }
            Kind::SlopeDistance {
                value,
                instrument_height,
                target_height,
                grid_factor,
            } if dim.has_horizontal() => scalar(
                Model::Slope {
                    hi: *instrument_height,
                    ht: *target_height,
                    factor: *grid_factor,
                },
                *value,
                sd2 + centring2,
            )?,
            Kind::Zenith {
                value,
                instrument_height,
                target_height,
                grid_factor,
            } if dim.has_vertical() => {
                let level = horizontal / grid_factor;
                scalar(
                    Model::Zenith {
                        hi: *instrument_height,
                        ht: *target_height,
                        factor: *grid_factor,
                    },
                    *value,
                    sd2 + c.height.powi(2) / (level * level),
                )?
            }
            Kind::HeightDifference { value } if dim.has_vertical() => {
                scalar(Model::Height, *value, sd2)?
            }
            Kind::Azimuth { value } if dim.has_horizontal() => scalar(Model::Azimuth, *value, sd2)?,
            Kind::Vector { delta, covariance } => {
                if settings.projection.is_none() {
                    return Err(AdjustError::NoProjection);
                }
                let tm = settings.projection.expect("checked");
                let (lat, lon) = tm.inverse(a[0], a[1]);
                let rot = enu_axes(lat, lon);
                let q = covariance;
                let cx =
                    nalgebra::Matrix3::new(q[0], q[1], q[2], q[1], q[3], q[4], q[2], q[4], q[5]);
                let r = nalgebra::Matrix3::from_fn(|i, j| rot[i][j]);
                let mut local = r * cx * r.transpose();
                local[(0, 0)] += centring2;
                local[(1, 1)] += centring2;
                local[(2, 2)] += c.height.powi(2);
                let comps: Vec<usize> = match dim {
                    Dimension::Horizontal => vec![0, 1],
                    Dimension::Vertical => vec![2],
                    Dimension::Full => vec![0, 1, 2],
                };
                let observed: Vec<f64> = comps
                    .iter()
                    .map(|&i| rot[i][0] * delta[0] + rot[i][1] * delta[1] + rot[i][2] * delta[2])
                    .collect();
                let cov =
                    DMatrix::from_fn(comps.len(), comps.len(), |i, j| local[(comps[i], comps[j])]);
                if cov.clone().cholesky().is_none() {
                    return Err(AdjustError::BadWeight { observation: k });
                }
                Prep {
                    source: Some(k),
                    model: Model::Vector { rot, comps },
                    from,
                    to,
                    observed,
                    cov,
                }
            }
            _ => continue,
        };
        preps.push(prep);
    }
    // Weighted control: a pseudo-observation of each held coordinate.
    for (i, p) in points.iter().enumerate() {
        for c in 0..3 {
            let hold = if c < 2 { p.horizontal } else { p.vertical };
            if let (Hold::Weighted(sd), Some(_)) = (hold, param[i][c]) {
                if sd.is_nan() || sd <= 0.0 {
                    return Err(AdjustError::BadControl {
                        point: p.name.clone(),
                    });
                }
                preps.push(Prep {
                    source: None,
                    model: Model::Control { comp: c },
                    from: i,
                    to: i,
                    observed: vec![start[i][c]],
                    cov: DMatrix::from_element(1, 1, sd * sd),
                });
            }
        }
    }
    let n_coord = unknowns;
    unknowns += sets.len();
    let equations: usize = preps.iter().map(|p| p.observed.len()).sum();

    // Approximate orientations: the circular mean of azimuth − reading.
    let mut orient = vec![0.0; sets.len()];
    for (s, slot) in orient.iter_mut().enumerate() {
        let (mut sx, mut sy) = (0.0, 0.0);
        for p in &preps {
            if let Model::Direction { set } = p.model {
                if set == s {
                    let (a, b) = (start[p.from], start[p.to]);
                    let az = (b[0] - a[0]).atan2(b[1] - a[1]);
                    sx += (az - p.observed[0]).cos();
                    sy += (az - p.observed[0]).sin();
                }
            }
        }
        *slot = sy.atan2(sx);
    }

    // The Cholesky factors of the covariances, once.
    let factors: Vec<DMatrix<f64>> = preps
        .iter()
        .map(|p| p.cov.clone().cholesky().expect("checked").l())
        .collect();

    let mut coords = start.clone();
    let mut datum: Option<(usize, DMatrix<f64>)> = None;
    let mut iterations = 0;
    let mut converged = false;
    let mut qxx = DMatrix::zeros(unknowns, unknowns);
    let holds_control = points.iter().any(|p| {
        (dim.has_horizontal() && p.horizontal != Hold::Free)
            || (dim.has_vertical() && p.vertical != Hold::Free)
    });

    while iterations < settings.max_iterations {
        iterations += 1;
        let lin: Vec<Linear> = preps
            .iter()
            .map(|p| linearise(&frame, p, &coords, &orient, &param, n_coord))
            .collect();
        let mut n = DMatrix::<f64>::zeros(unknowns, unknowns);
        let mut u = DVector::<f64>::zeros(unknowns);
        for (l, f) in lin.iter().zip(&factors) {
            let aw = f.solve_lower_triangular(&l.a).expect("positive");
            let ww = f.solve_lower_triangular(&l.misclosure).expect("positive");
            let atw = aw.transpose();
            let nb = &atw * &aw;
            let ub = &atw * &ww;
            for (i, &pi) in l.params.iter().enumerate() {
                u[pi] += ub[i];
                for (j, &pj) in l.params.iter().enumerate() {
                    n[(pi, pj)] += nb[(i, j)];
                }
            }
        }
        if datum.is_none() {
            datum = Some(find_datum(&n, n_coord, points, &param, holds_control)?);
        }
        let (defect, g) = datum.as_ref().expect("set");
        let dx = solve(&n, &u, *defect, g, &mut qxx);
        let mut largest = 0.0_f64;
        for (i, pp) in param.iter().enumerate() {
            for c in 0..3 {
                if let Some(k) = pp[c] {
                    coords[i][c] += dx[k];
                    largest = largest.max(dx[k].abs());
                }
            }
        }
        for (s, o) in orient.iter_mut().enumerate() {
            *o += dx[n_coord + s];
        }
        if largest < settings.tolerance {
            converged = true;
            break;
        }
    }
    let (defect, _) = datum.expect("one iteration at least");
    // The last solution's Qxx is at the coordinates before its (tiny)
    // correction; residuals come from the final coordinates.
    let lin: Vec<Linear> = preps
        .iter()
        .map(|p| linearise(&frame, p, &coords, &orient, &param, n_coord))
        .collect();

    // Residuals and their statistics.
    let dof = (equations + defect).saturating_sub(unknowns);
    let mut vtpv = 0.0;
    let mut rows = Vec::new();
    let mut groups: Vec<(GroupStatistics, f64)> = Vec::new();
    for ((p, l), f) in preps.iter().zip(&lin).zip(&factors) {
        let v = -&l.misclosure; // adjusted minus observed
        let vw = f.solve_lower_triangular(&v).expect("positive");
        vtpv += vw.dot(&vw);
        let label = p
            .source
            .map_or("Control", |k| network.observations[k].kind.label());
        let g = match groups.iter().position(|(g, _)| g.label == label) {
            Some(g) => g,
            None => {
                groups.push((
                    GroupStatistics {
                        label,
                        count: 0,
                        redundancy: 0.0,
                        reference_factor: None,
                    },
                    0.0,
                ));
                groups.len() - 1
            }
        };
        groups[g].0.count += p.observed.len();
        groups[g].1 += vw.dot(&vw);
        // Qxx of the involved unknowns.
        let m = l.params.len();
        let q = DMatrix::from_fn(m, m, |i, j| qxx[(l.params[i], l.params[j])]);
        let qll_hat = &l.a * q * l.a.transpose();
        for r in 0..p.observed.len() {
            let var = p.cov[(r, r)];
            let var_adj = qll_hat[(r, r)].max(0.0);
            let qvv = (var - var_adj).max(0.0);
            let redundancy = (qvv / var).clamp(0.0, 1.0);
            groups[g].0.redundancy += redundancy;
            let checked = redundancy > 1e-3;
            let standardized = checked.then(|| v[r] / qvv.sqrt());
            let source = match (p.source, &p.model) {
                (Some(index), Model::Vector { comps, .. }) => Source::Observation {
                    index,
                    component: comps[r],
                },
                (Some(index), _) => Source::Observation {
                    index,
                    component: 0,
                },
                (None, Model::Control { comp }) => Source::Control {
                    point: p.from,
                    component: *comp,
                },
                (None, _) => unreachable!("only control rows have no source"),
            };
            rows.push(ObservationResult {
                source,
                angular: p.model.angular(),
                observed: p.observed[r],
                adjusted: p.observed[r] + v[r],
                residual: v[r],
                sd: var.sqrt(),
                sd_adjusted: var_adj.sqrt(),
                redundancy,
                standardized,
                tau: None,
                flagged: false,
            });
        }
    }
    let groups = groups
        .into_iter()
        .map(|(mut g, sum)| {
            g.reference_factor = (g.redundancy > 1e-6).then(|| (sum / g.redundancy).sqrt());
            g
        })
        .collect();
    let variance = if dof > 0 { vtpv / dof as f64 } else { 1.0 };
    let reference_factor = variance.sqrt();
    let alpha = 1.0 - settings.confidence;
    let chi_square = (dof > 0).then(|| {
        let lower = stats::chi_square_quantile(alpha / 2.0, dof as f64);
        let upper = stats::chi_square_quantile(1.0 - alpha / 2.0, dof as f64);
        ChiSquare {
            lower,
            upper,
            passed: (lower..=upper).contains(&vtpv),
        }
    });
    let tested = rows.iter().filter(|r| r.standardized.is_some()).count();
    let tau_critical = stats::tau_critical(tested, dof, settings.tau_significance);
    for r in &mut rows {
        if let Some(w) = r.standardized {
            let tau = w / reference_factor;
            r.tau = Some(tau);
            // A residual within its own standard deviation is never a
            // blunder, however small the reference factor makes tau.
            r.flagged = tau_critical.is_some_and(|t| tau.abs() > t) && w.abs() > 1.0;
        }
    }
    let scaled = settings.scale_by_reference_factor && dof > 0;
    let scale = if scaled { variance } else { 1.0 };
    for r in &mut rows {
        r.sd_adjusted *= scale.sqrt();
    }

    // Points.
    let k2 = stats::chi_square_quantile(settings.confidence, 2.0).sqrt();
    let k1 = stats::normal_two_sided(settings.confidence);
    let var_of = |k: Option<usize>| k.map(|k| qxx[(k, k)] * scale);
    let out_points = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let [ke, kn, kh] = param[i];
            let ellipse = ke.zip(kn).map(|(ke, kn)| {
                let (see, snn, sen) = (
                    qxx[(ke, ke)] * scale,
                    qxx[(kn, kn)] * scale,
                    qxx[(ke, kn)] * scale,
                );
                let mean = (see + snn) / 2.0;
                let half = (((see - snn) / 2.0).powi(2) + sen * sen).sqrt();
                let azimuth = (0.5 * (2.0 * sen).atan2(snn - see)).rem_euclid(PI);
                Ellipse {
                    semi_major: k2 * (mean + half).max(0.0).sqrt(),
                    semi_minor: k2 * (mean - half).max(0.0).sqrt(),
                    azimuth,
                }
            });
            let sd_elevation = var_of(kh).map(|v| v.max(0.0).sqrt());
            AdjustedPoint {
                name: p.name.clone(),
                east: coords[i][0],
                north: coords[i][1],
                elevation: coords[i][2],
                d_east: coords[i][0] - start[i][0],
                d_north: coords[i][1] - start[i][1],
                d_elevation: coords[i][2] - start[i][2],
                sd_east: var_of(ke).map(|v| v.max(0.0).sqrt()),
                sd_north: var_of(kn).map(|v| v.max(0.0).sqrt()),
                sd_elevation,
                ellipse,
                height_error: sd_elevation.map(|s| k1 * s),
                horizontal: p.horizontal,
                vertical: p.vertical,
            }
        })
        .collect();
    let orientations = sets
        .iter()
        .enumerate()
        .map(|(s, (name, station))| Orientation {
            set: name.clone(),
            station: points[*station].name.clone(),
            value: orient[s].rem_euclid(2.0 * PI),
            sd: (qxx[(n_coord + s, n_coord + s)] * scale).max(0.0).sqrt(),
        })
        .collect();

    Ok(Adjustment {
        dimension: dim,
        datum: if defect > 0 {
            Datum::Free { defect }
        } else {
            Datum::Constrained
        },
        points: out_points,
        orientations,
        observations: rows,
        groups,
        iterations,
        converged,
        equations,
        unknowns,
        dof,
        vtpv,
        reference_factor,
        chi_square,
        tau_critical,
        confidence: settings.confidence,
        scaled,
    })
}

/// The partial derivatives and misclosures of one observation, by central
/// differences (1 mm on coordinates; the orientation enters linearly).
fn linearise(
    frame: &Frame,
    prep: &Prep,
    coords: &[[f64; 3]],
    orient: &[f64],
    param: &[[Option<usize>; 3]],
    n_coord: usize,
) -> Linear {
    let base = |i: usize| coords[i];
    let value = frame.eval(prep, &base, orient);
    let k = value.len();
    let mut misclosure = DVector::zeros(k);
    for r in 0..k {
        let d = prep.observed[r] - value[r];
        misclosure[r] = if prep.model.angular() { wrap(d) } else { d };
    }
    let mut involved: Vec<(usize, usize)> = vec![prep.from, prep.to]
        .into_iter()
        .chain(match prep.model {
            Model::Angle { back } => Some(back),
            _ => None,
        })
        .flat_map(|p| (0..3).map(move |c| (p, c)))
        .filter(|&(p, c)| param[p][c].is_some())
        .collect();
    involved.sort_unstable();
    involved.dedup();
    let mut params: Vec<usize> = involved
        .iter()
        .map(|&(p, c)| param[p][c].expect("filtered"))
        .collect();
    let set = match prep.model {
        Model::Direction { set } => Some(set),
        _ => None,
    };
    let mut a = DMatrix::zeros(k, params.len() + usize::from(set.is_some()));
    const H: f64 = 1e-3;
    for (j, &(p, c)) in involved.iter().enumerate() {
        let shifted = |delta: f64| {
            move |i: usize| {
                let mut x = coords[i];
                if i == p {
                    x[c] += delta;
                }
                x
            }
        };
        let plus = frame.eval(prep, &shifted(H), orient);
        let minus = frame.eval(prep, &shifted(-H), orient);
        for r in 0..k {
            let mut d = plus[r] - minus[r];
            if prep.model.angular() {
                d = wrap(d);
            }
            a[(r, j)] = d / (2.0 * H);
        }
    }
    if let Some(s) = set {
        a[(0, params.len())] = -1.0;
        params.push(n_coord + s);
    }
    Linear {
        params,
        a,
        misclosure,
    }
}

/// The datum defect of the normal matrix `n` and, for a free network, the
/// inner constraints that remove it (unknowns × defect).
fn find_datum(
    n: &DMatrix<f64>,
    n_coord: usize,
    points: &[NetworkPoint],
    param: &[[Option<usize>; 3]],
    holds_control: bool,
) -> Result<(usize, DMatrix<f64>), AdjustError> {
    let u = n.nrows();
    // Equilibrate, then look for (near) zero eigenvalues.
    let d: Vec<f64> = (0..u)
        .map(|i| {
            let x = n[(i, i)];
            if x > 0.0 {
                1.0 / x.sqrt()
            } else {
                1.0
            }
        })
        .collect();
    let scaled = DMatrix::from_fn(u, u, |i, j| n[(i, j)] * d[i] * d[j]);
    let eigen = scaled.symmetric_eigen();
    let largest = eigen.eigenvalues.iter().fold(0.0_f64, |m, &x| m.max(x));
    let null: Vec<usize> = (0..u)
        .filter(|&i| eigen.eigenvalues[i] < 1e-10 * largest)
        .collect();
    if null.is_empty() {
        return Ok((0, DMatrix::zeros(u, 0)));
    }
    // The null vectors in the unknowns' own units.
    let z = DMatrix::from_fn(u, null.len(), |i, j| {
        eigen.eigenvectors[(i, null[j])] * d[i]
    });
    let named = |z: &DMatrix<f64>| {
        // The points that move most along the null vectors.
        let mut weight: Vec<(f64, usize)> = param
            .iter()
            .enumerate()
            .map(|(i, pp)| {
                let w: f64 = pp
                    .iter()
                    .flatten()
                    .map(|&k| (0..z.ncols()).map(|j| z[(k, j)].powi(2)).sum::<f64>())
                    .sum();
                (w, i)
            })
            .filter(|(w, _)| *w > 0.0)
            .collect();
        weight.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top = weight.first().map_or(0.0, |w| w.0);
        weight
            .iter()
            .filter(|(w, _)| *w > 0.1 * top)
            .take(10)
            .map(|(_, i)| points[*i].name.clone())
            .collect::<Vec<_>>()
    };
    // A free network can only lack translations, a rotation and a scale;
    // anything more is a point the observations do not reach.
    let max_defect = if param.iter().any(|p| p[0].is_some()) {
        if param.iter().any(|p| p[2].is_some()) {
            7
        } else {
            4
        }
    } else {
        1
    };
    if holds_control || null.len() > max_defect {
        return Err(AdjustError::NotDetermined { points: named(&z) });
    }
    // Inner constraints over the datum points' coordinates: Cᵀ Z.
    let any_datum = points.iter().any(|p| p.datum);
    let mut g = DMatrix::zeros(u, null.len());
    for (i, pp) in param.iter().enumerate() {
        if any_datum && !points[i].datum {
            continue;
        }
        for &k in pp.iter().flatten() {
            debug_assert!(k < n_coord);
            for j in 0..null.len() {
                g[(k, j)] = z[(k, j)];
            }
        }
    }
    if g.clone()
        .svd(false, false)
        .rank(1e-9 * g.amax().max(1e-300))
        < null.len()
    {
        return Err(AdjustError::NotDetermined { points: named(&z) });
    }
    Ok((null.len(), g))
}

/// Solve the normal equations, bordered by the inner constraints `g` for
/// a free network, and leave the cofactor matrix of the unknowns in `qxx`.
fn solve(
    n: &DMatrix<f64>,
    u: &DVector<f64>,
    defect: usize,
    g: &DMatrix<f64>,
    qxx: &mut DMatrix<f64>,
) -> DVector<f64> {
    let m = n.nrows();
    if defect == 0 {
        if let Some(ch) = n.clone().cholesky() {
            *qxx = ch.inverse();
            return ch.solve(u);
        }
    }
    let size = m + defect;
    let mut big = DMatrix::zeros(size, size);
    big.view_mut((0, 0), (m, m)).copy_from(n);
    big.view_mut((0, m), (m, defect)).copy_from(g);
    big.view_mut((m, 0), (defect, m)).copy_from(&g.transpose());
    let lu = big.lu();
    let inverse = lu
        .try_inverse()
        .unwrap_or_else(|| DMatrix::from_element(size, size, f64::NAN));
    *qxx = inverse.view((0, 0), (m, m)).into_owned();
    let mut rhs = DVector::zeros(size);
    rhs.rows_mut(0, m).copy_from(u);
    let x = &inverse * rhs;
    x.rows(0, m).into_owned()
}
