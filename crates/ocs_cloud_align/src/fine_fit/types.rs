//! The settings of the fine fit and what it answers.

use crate::cloud::{Cloud, CloudIndex, Pose};
use crate::math::{Stats, Vec3};
use crate::points_fit::ScaleMode;
use crate::positions::OtherPositionsOptions;
use crate::see_through::{SeeThrough, SeeThroughOptions};

use super::reasons::{Note, Reason};

/// How the distances are measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// The distance from the point of the scan to place to the surface of the
    /// scan that is already placed.
    PointToPlane,
    /// The distance between the two surfaces, using the mean of the two
    /// normals, so that neither scan has the advantage.
    PlaneToPlane,
}

/// Which way to measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodChoice {
    /// Run both and take the one with the better numbers.
    Auto,
    PointToPlane,
    PlaneToPlane,
}

/// How the level of the scan to place is handled.
#[derive(Clone, Copy, Debug)]
pub enum FitLevel {
    /// The scan may be tipped as well as turned.
    Free,
    /// The scan stays level: only the heading and the shift are fitted.
    Held,
    /// The scan may be tipped, but the level is held with this accuracy, in
    /// radians.
    WithAccuracy(f64),
}

/// The weighting that keeps things which moved from pulling the fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RobustKind {
    /// The weight falls off gently.
    Huber,
    /// The weight cuts the big misses off completely.
    Tukey,
}

/// The settings of the weighting.
#[derive(Clone, Copy, Debug)]
pub struct RobustOptions {
    pub kind: RobustKind,
    /// How many median spreads a miss may be before it counts less.
    pub factor: f64,
    /// The smallest spread used, so that a very good fit does not cut
    /// everything off. It is also the smallest noise the accuracies of the
    /// pose are worked out with.
    pub min_spread: f64,
}

/// The settings of the fine fit.
#[derive(Clone, Debug)]
pub struct FineFitOptions {
    /// The distance the search starts at, in metres.
    pub search_start: f64,
    /// How much smaller the search distance gets at each step.
    pub search_step: f64,
    /// The distance the search stops at. It stops earlier, and says so, when
    /// the points of the scans are further apart than this.
    pub search_end: f64,
    /// How many rounds at each search distance.
    pub max_iterations: usize,
    /// How the level is handled.
    pub level: FitLevel,
    /// How the scale is handled. A solved scale is plan only.
    pub scale: ScaleMode,
    /// The weighting.
    pub robust: RobustOptions,
    /// The smallest share of the scan that has to find its partner.
    pub min_overlap_share: f64,
    /// The biggest miss that is still accepted, in metres.
    pub max_miss: f64,
    /// The spacing of the thinned copy, as a part of the search distance.
    pub thin_ratio: f64,
    /// Which way to measure.
    pub method: MethodChoice,
    /// Points whose neighbourhood is less flat than this are left out, so that
    /// vegetation and edges do not pull. None means leave nothing out.
    pub max_flatness: Option<f64>,
    /// The accuracy above which a direction is called weak, in metres for a
    /// slide and in radians for a turn.
    pub weak_slide_accuracy: f64,
    pub weak_turn_accuracy: f64,
    /// The smallest move that still counts as a move, in metres.
    pub min_move: f64,
    /// The smallest turn that still counts as a turn, in radians.
    pub min_turn: f64,
    /// The biggest move the fit may make in one step, in metres. A bigger
    /// move means the start is wrong.
    pub max_move: f64,
    /// The biggest turn the fit may make in one step, in radians.
    pub max_turn: f64,
    /// How far the scale that would fit may be from the scale in use before
    /// the scan is said to have been scaled twice. It is in metres for every
    /// metre of distance from the scanner: a scale of 0.9996 puts the misses
    /// 0.4 mm further out for every metre.
    pub grow_slope: f64,
    /// How far the scan may lean against the placed scans when the level is
    /// held, in radians. When the misses clearly ask for more, the level that
    /// is held is wrong and so is the answer: it is "not found".
    pub max_lean: f64,
    /// How many times its own accuracy a scale difference or a lean must be
    /// before it counts as clear.
    pub clear_factor: f64,
    /// The angle two normals may differ by and still be the same surface, in
    /// radians. A point is only matched to a surface that looks the same way
    /// within this angle, so the front of a wall is never matched to its
    /// back, and a point on the ground is never matched to a wall.
    pub max_normal_angle: f64,
    /// How many times bigger the hold on a direction must be than the hold
    /// that is only the scatter of the normals. A direction under this is
    /// not held by the overlap: the scan is left where it was put in that
    /// direction, and the direction is named as weak.
    pub min_hold: f64,
    /// How far the scan may still have moved over the last half of its last
    /// rounds, in metres, when it runs out of rounds without coming to rest.
    /// More than this and the answer is "not settled". A turn is counted as
    /// the way it moves a point at the typical distance from the scanner.
    pub max_unsettled_move: f64,
    /// Look for points of one scan that stand in air the other scanner looked
    /// through, and refuse the answer when there are too many. None leaves
    /// this check out.
    pub see_through: Option<SeeThroughOptions>,
    /// Look for other places where the scan fits as well, and compare. None
    /// leaves this out: the answer is then the place the start led to.
    pub other_positions: Option<OtherPositionsOptions>,
}

/// A scan that is already placed, with the index that the fit searches.
#[derive(Clone, Copy)]
pub struct PlacedScan<'a> {
    pub cloud: &'a Cloud,
    pub index: &'a CloudIndex,
}

/// What happened at one search distance.
#[derive(Clone, Debug)]
pub struct FitStep {
    /// The search distance of this step.
    pub search_distance: f64,
    /// How many rounds it took.
    pub iterations: usize,
    /// How many points took part.
    pub points_used: usize,
    /// The share of the scan that found its partner.
    pub overlap_share: f64,
    /// The middle and the spread of the misses.
    pub residual: Stats,
    /// How far the scan moved in this step.
    pub shift_change: f64,
    /// How far the scan turned in this step.
    pub turn_change: f64,
    /// True when the round ended because the fit had stopped moving, and not
    /// because it ran out of rounds.
    pub settled: bool,
}

/// How well each placed scan fitted.
#[derive(Clone, Debug)]
pub struct TargetFit {
    /// The name of the scan that was fitted against.
    pub name: String,
    /// How many points of the scan to place found a partner here.
    pub points_used: usize,
    /// The share of the scan to place that found a partner here.
    pub share: f64,
    /// The middle and the spread of the misses against this scan.
    pub residual: Stats,
}

/// How well the pose is known.
#[derive(Clone, Copy, Debug)]
pub struct PoseAccuracy {
    /// The accuracy of the shift in east, north and up, in metres.
    pub shift: [f64; 3],
    /// The accuracy of the turn about east, north and up, in radians. Zero
    /// means the turn is held and is exactly right.
    pub turn: [f64; 3],
    /// The accuracy of the scale, when the scale was solved.
    pub scale: Option<f64>,
}

/// A direction in which the fit can move without the other scans noticing.
#[derive(Clone, Debug)]
pub struct WeakDirection {
    /// True for a slide, false for a turn.
    pub slide: bool,
    /// The direction in the world.
    pub direction: Vec3,
    /// How far the fit could move this way, in metres for a slide and in
    /// radians for a turn.
    pub accuracy: f64,
    /// For a slide, when the overlap is clearly longer one way than the
    /// other: whether it goes along that way or across it.
    pub along_overlap: Option<bool>,
}

/// The lines of the world a loose direction can lie along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldAxis {
    East,
    North,
    Up,
}

/// The result of a fine fit.
#[derive(Clone, Debug)]
pub struct FineFitResult {
    /// Where the scan goes.
    pub pose: Pose,
    /// The scale that was used.
    pub scale: f64,
    /// True when the scale was solved.
    pub scale_solved: bool,
    /// Which way the distances were measured.
    pub method: Method,
    /// Why that way was chosen.
    pub method_reason: String,
    /// What happened at each search distance.
    pub steps: Vec<FitStep>,
    /// The share of the scan that found its partner.
    pub overlap_share: f64,
    /// The middle and the spread of the misses.
    pub residual: Stats,
    /// The same with the point to plane measure.
    pub point_to_plane: Option<Stats>,
    /// The same with the plane to plane measure.
    pub plane_to_plane: Option<Stats>,
    /// How well the pose is known.
    pub accuracies: PoseAccuracy,
    /// The same as a covariance: the shift in metres, then the turn about
    /// east, north and up in radians, or only the heading when the level is
    /// held.
    pub covariance: Option<Vec<Vec<f64>>>,
    /// The directions in which the fit is loose.
    pub weak_directions: Vec<WeakDirection>,
    /// True when the normals of one of the scans are only lines: the side of
    /// the surfaces is then not known, and nothing in the answer depends on
    /// it.
    pub normals_are_lines: bool,
    /// The points that stand in air the other scanner looked through. None
    /// when that was not asked for, or when no scanner position is known.
    pub see_through: Option<SeeThrough>,
    /// The other places that were fitted and compared with this one.
    pub others: Vec<OtherPosition>,
    /// How each placed scan fitted.
    pub per_target: Vec<TargetFit>,
    /// Things the surveyor should know.
    pub notes: Vec<Note>,
}

/// Why the fit did not find the answer.
#[derive(Clone, Debug)]
pub struct NotFound {
    pub reason: Reason,
    /// Where in the fit it gave up.
    pub stage: String,
    /// The share of the scan that found its partner.
    pub overlap_share: f64,
    /// The middle and the spread of the misses at that point.
    pub residual: Stats,
}

/// A fit that was still on its way when it ran out of rounds.
#[derive(Clone, Debug)]
pub struct NotSettled {
    /// Where it had got to, with all its numbers. This is not an answer.
    pub result: Box<FineFitResult>,
    /// How far it still moved over the last half of its last rounds, in
    /// metres.
    pub moved: f64,
    /// How far it still turned over the same rounds, in radians.
    pub turned: f64,
    /// The same in plain words.
    pub reason: String,
}

/// Another place where the scan was fitted, to compare.
#[derive(Clone, Debug)]
pub struct OtherPosition {
    /// Where it came to rest.
    pub pose: Pose,
    /// How far that is from the answer, in metres, and how far turned, in
    /// radians.
    pub apart: f64,
    pub turned: f64,
    /// The share of the scan that found its partner there, and the spread of
    /// the misses. They do not decide: a wrong place often shares more.
    pub overlap_share: f64,
    pub residual: Stats,
    /// The points in air the other scanner looked through.
    pub see_through: Option<SeeThrough>,
    /// What decides: the share of the points that stand in the air there and
    /// not at the answer, without the biggest things, which can have moved;
    /// and the other way round.
    pub speaks_against: f64,
    pub speaks_for: f64,
    /// False when the fit there had not come to rest.
    pub settled: bool,
}

/// One of the places that cannot be told apart.
#[derive(Clone, Debug)]
pub struct EqualPlace {
    pub pose: Pose,
    /// How far the points of the scan lie from where the picks put them, as
    /// the root of the mean square in metres, and how far the scan is turned
    /// from there, in radians.
    pub from_start: f64,
    pub turned_from_start: f64,
    pub overlap_share: f64,
    pub see_through: Option<SeeThrough>,
    /// The middle and the spread of the misses there, how well the place is
    /// known, and the directions in which it is loose.
    pub residual: Stats,
    pub accuracies: PoseAccuracy,
    pub weak_directions: Vec<WeakDirection>,
}

/// Two places fit, and nothing the scans show tells which one is right.
#[derive(Clone, Debug)]
pub struct Ambiguous {
    /// False when nobody knows where a scanner stood: then the air it looked
    /// through cannot tell the places apart.
    pub scanners_known: bool,
    /// The two places, with all their numbers. The first one is the place the
    /// start led to when that is one of those that cannot be told apart.
    pub first: Box<FineFitResult>,
    pub second: Box<FineFitResult>,
    /// How far apart they are, in metres, and how far turned, in radians.
    pub apart: f64,
    pub turned: f64,
    /// All the places that cannot be told apart: the first, the second, and
    /// the rest if there are more.
    pub places: Vec<EqualPlace>,
    /// The places that were fitted too and are clearly worse than the best.
    pub worse: Vec<EqualPlace>,
    /// Which of the places agrees with the picks, when the accuracy of the
    /// picks is given and only one of them does. The picks can be one beam
    /// off too, so this is a hint for the surveyor and not an answer.
    pub agrees_with_picks: Option<usize>,
    /// The same in plain words.
    pub reason: String,
}

/// What a fine fit came to.
#[derive(Clone, Debug)]
pub enum FineFitOutcome {
    Found(Box<FineFitResult>),
    /// The fit was still moving when it ran out of rounds: more rounds, or a
    /// better start, may bring it to an answer.
    NotSettled(NotSettled),
    /// The scan fits at more than one place and the scans do not show which
    /// is right: a target, a better look or the surveyor has to say.
    Ambiguous(Ambiguous),
    NotFound(NotFound),
    Cancelled,
}

impl FineFitOutcome {
    /// The result, when the fit found the answer.
    pub fn found(&self) -> Option<&FineFitResult> {
        match self {
            FineFitOutcome::Found(r) => Some(r),
            _ => None,
        }
    }

    /// A note to add to the result.
    pub(super) fn with_note(mut self, note: Note) -> FineFitOutcome {
        match &mut self {
            FineFitOutcome::Found(r) => r.notes.push(note),
            FineFitOutcome::NotSettled(n) => n.result.notes.push(note),
            _ => {}
        }
        self
    }
}

/// One row of the least squares: the miss and how it moves with the pose.
#[derive(Clone, Copy, Debug)]
pub(super) struct Match {
    pub(super) residual: f64,
    pub(super) jac: [f64; 7],
    pub(super) target: usize,
    pub(super) distance: f64,
    /// The point it was matched to, in the world.
    pub(super) q: Vec3,
    /// The point of the scan to place, in the world.
    pub(super) w: Vec3,
    /// The normal of the scan that is already placed, in the world.
    pub(super) n_target: Vec3,
    /// The normal of the scan to place, in the world.
    pub(super) n_source: Vec3,
    /// The point of the scan to place, turned but not scaled.
    pub(super) rv: Vec3,
}

/// The limits the matching works within.
#[derive(Clone, Copy, Debug)]
pub(super) struct MatchLimits {
    /// The angle two normals may differ by and still be the same surface.
    pub(super) max_normal_angle: f64,
    /// The flatness above which the normal of a point is not to be
    /// trusted. None means every flatness is trusted.
    pub(super) max_flatness: Option<f64>,
}

/// A normal is a unit vector, so a normal that is there has a length of
/// one. A point with too few neighbours has no normal at all and its length
/// is zero.
pub(super) const NORMAL_MIN: f64 = 0.5;

/// How the parameters of the fit are laid out.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub(super) free_level: bool,
    pub(super) with_scale: bool,
}

impl Layout {
    pub(super) fn count(self) -> usize {
        (if self.free_level { 6 } else { 4 }) + usize::from(self.with_scale)
    }

    pub(super) fn scale_at(self) -> Option<usize> {
        if self.with_scale {
            Some(self.count() - 1)
        } else {
            None
        }
    }
}
