//! How well two scans fit where they are put, without moving anything.

use super::round::match_points;
use super::run::pick_points;
use super::types::{FineFitOptions, FitLevel, Layout, MatchLimits, Method, PlacedScan};
use super::words::share_within;
use crate::cloud::{Cloud, CloudIndex, Pose};
use crate::math::Vec3;

/// What a look at two scans has shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Misfit {
    /// How many points found a partner, and which share of the scan lies
    /// within the biggest miss that is accepted.
    pub points: usize,
    pub overlap_share: f64,
    /// The root of the mean square of the misses, in metres.
    pub rms: f64,
    /// The middle of the overlap in the world, and how far it reaches: the
    /// root of the mean square of the distances from it.
    pub centre: Vec3,
    pub reach: f64,
}

/// Look at the scan `source`, put at `pose` with its own scale, against the
/// scan `target`, with partners looked for `within` this distance in metres:
/// the last search distance of the fit, as points of two scans that lie far
/// apart find no partner close by. None when no point of it has a partner.
pub fn misfit(
    (source, source_index): (&Cloud, &CloudIndex),
    pose: Pose,
    target: PlacedScan<'_>,
    within: f64,
    options: &FineFitOptions,
) -> Option<Misfit> {
    let kept = pick_points((options.thin_ratio * within).max(1e-9), source_index, options).kept;
    let matches = match_points(
        &kept,
        source,
        source_index,
        source.origin(),
        &[target],
        pose,
        source.scale_value(),
        within,
        Method::PointToPlane,
        Layout { free_level: !matches!(options.level, FitLevel::Held), with_scale: false },
        MatchLimits { max_normal_angle: options.max_normal_angle, max_flatness: options.max_flatness },
    );
    let count = matches.len() as f64;
    let first = matches.first()?.w;
    // Round the first point, so that nothing is lost in large coordinates.
    let centre = first + matches.iter().fold(Vec3::ZERO, |sum, m| sum + (m.w - first)) / count;
    let reach = (matches.iter().map(|m| (m.w - centre).norm2()).sum::<f64>() / count).sqrt();
    let rms = (matches.iter().map(|m| m.residual * m.residual).sum::<f64>() / count).sqrt();
    let overlap_share = share_within(&matches, options.max_miss, kept.len());
    Some(Misfit { points: matches.len(), overlap_share, rms, centre, reach })
}
