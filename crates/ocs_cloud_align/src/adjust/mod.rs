//! The adjustment of all placed scans together.
//!
//! It works as the adjustment of a survey network does. Every two scans that
//! overlap are fitted onto each other, which gives one link: how the one lies
//! to the other, and how well that is known. All links, and points with known
//! coordinates, are then adjusted by least squares. Scans that are fixed do
//! not move. Scans that hang together, a group, move as one body.
//!
//! Links rather than all points at once, because the points of a scan share
//! errors: a pair with many points is not better by as much as their number
//! says. A link can also be checked: loops of links have to close, and what
//! does not agree is named. Nothing is left out unless the caller says so.

mod loops;
mod motion;
mod network;
mod pairs;
mod suspects;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

pub use motion::Motion;
pub use pairs::{PairFit, PairLink, PairRefusal};

use crate::cloud::{bbox, Cloud, CloudIndex};
use crate::fine_fit::{misfit, FineFitOptions, FitLevel, Misfit, PlacedScan, PoseAccuracy, WeakDirection};
use crate::math::{sym3_eigen, Mat3, Vec3};
use crate::watch::Watch;
use motion::{carried, Cov6};
use network::{solve, Control, Limits, Link, Miss};

/// A scan that takes part, where it lies now: with its pose and its scale.
#[derive(Clone, Copy)]
pub struct Station<'a> {
    pub cloud: &'a Cloud,
    pub index: &'a CloudIndex,
    /// The body it moves with; none when it is fixed.
    pub body: Option<usize>,
}

/// A point of a scan whose coordinates are known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub station: usize,
    /// Where it lies now, in the world.
    pub at: Vec3,
    pub known: Vec3,
    /// How well it is known and was marked, in metres.
    pub accuracy: f64,
    /// False: it only checks, and pulls on nothing.
    pub used: bool,
}

/// The settings of the adjustment, all handed in.
#[derive(Clone, Debug)]
pub struct AdjustOptions {
    /// The fit of one pair. Its level is that of the whole adjustment; its
    /// scale is not used, every scan keeps its own.
    pub fit: FineFitOptions,
    /// The search distance and its step for a pair that finds nothing with
    /// those of `fit`, in metres.
    pub wide_start: f64,
    pub wide_step: f64,
    /// The share of a scan near another one from which on the two should fit.
    pub overlaps_well: f64,
    /// How many points of a scan are looked at to see whether two overlap.
    pub sample: usize,
    /// The best a link can be known, in metres: what the points of a scan
    /// have in common is not seen in their scatter.
    pub link_accuracy: f64,
    /// How many times its accuracy a miss must be to count as clear.
    pub clear_factor: f64,
    /// A link or a target that misses by less, in metres, does not disagree.
    pub disagrees: f64,
    /// The same for a link inside a body, against how the body holds it.
    pub inside_disagrees: f64,
    /// How often it looks for scans that overlap only once they have moved.
    pub rounds: usize,
}

impl AdjustOptions {
    fn free_level(&self) -> bool {
        !matches!(self.fit.level, FitLevel::Held)
    }
}

/// What a pair does in the adjustment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairUse {
    /// It is one of the links that are adjusted.
    Adjusted,
    /// Both scans are fixed or move together: it only checks how they lie.
    Inside,
    /// The user left it out.
    LeftOut,
    /// Its fit gave no link.
    NoLink,
    /// Neither scan hangs on anything fixed.
    HangsLoose,
}

/// A pair after the adjustment.
#[derive(Clone, Debug)]
pub struct PairState {
    /// Its place in the list of fits.
    pub fit: usize,
    pub a: usize,
    pub b: usize,
    pub role: PairUse,
    /// How far the pair lies from its own best fit, before and after, in
    /// metres; without the directions its overlap does not hold.
    pub before: f64,
    pub after: f64,
    /// The misses of the points and the overlap, where the scans lie after.
    pub misfit: Option<Misfit>,
    /// How much of the link is checked by the others, from 0 to 1.
    pub checked: f64,
    /// Its miss against what was to be expected: about 1.
    pub ratio: f64,
    pub disagrees: bool,
    /// The scans overlap well and still do not fit onto each other.
    pub should_have_fitted: bool,
}

/// A scan after the adjustment.
#[derive(Clone, Debug)]
pub struct StationState {
    /// How far its middle moves, and how it turns.
    pub shift: Vec3,
    pub turn: Vec3,
    /// How far its points move: the root of the mean square.
    pub moved: f64,
    /// How well it is known now, at its middle and against the fixed scans.
    /// None when it is fixed, or hangs on nothing.
    pub accuracy: Option<PoseAccuracy>,
    /// The directions nothing holds.
    pub loose: Vec<WeakDirection>,
    /// It is fixed, or hangs on something that is.
    pub held: bool,
    /// Every link on its way to something fixed is checked by another one.
    pub checked: bool,
}

/// A target after the adjustment.
#[derive(Clone, Copy, Debug)]
pub struct MarkState {
    /// Where it lies less where it belongs.
    pub before: Vec3,
    pub after: Vec3,
    pub ratio: f64,
    pub disagrees: bool,
}

/// A loop of pairs, and by how much it does not close.
#[derive(Clone, Debug)]
pub struct Loop {
    /// The pairs, as places in the list of pairs.
    pub pairs: Vec<usize>,
    /// Without the directions one of its links does not hold: there it says
    /// nothing.
    pub shift: Vec3,
    /// There are such directions.
    pub loose: bool,
    pub turn: Vec3,
    pub ratio: f64,
    pub disagrees: bool,
}

/// What is likely to be wrong when the network disagrees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suspects {
    /// Without any one of these pairs the rest agrees. One alone is the likely
    /// mistake; of several the scans do not show which.
    pub pairs: Vec<usize>,
    pub marks: Vec<usize>,
    /// Without one of these scans, and those that move with it, the rest
    /// agrees; no single pair explains it.
    pub stations: Vec<usize>,
    /// Scans that do not lie to the others of their body as they should.
    pub inside: Vec<usize>,
}

/// The scans after the adjustment. Nothing was moved yet.
#[derive(Clone, Debug)]
pub struct Adjusted {
    /// The base the motions are round, and one for every body.
    pub base: Vec3,
    pub motions: Vec<Motion>,
    pub stations: Vec<StationState>,
    pub pairs: Vec<PairState>,
    pub marks: Vec<MarkState>,
    pub loops: Vec<Loop>,
    pub suspects: Suspects,
    /// How many times larger the misses are than expected; none when nothing
    /// is measured twice. The accuracies have it in them when it is over 1.
    pub spread: Option<f64>,
    pub redundancy: f64,
}

impl Adjusted {
    /// Where a point of the world goes with a body.
    pub fn moved(&self, body: Option<usize>, p: Vec3) -> Vec3 {
        body.map_or(p, |b| self.base + self.motions[b].apply(p - self.base))
    }

    /// Nothing in it disagrees, inside the bodies or between them, and all
    /// that overlap well fit.
    pub fn agrees(&self) -> bool {
        !self.pairs.iter().any(|p| (p.disagrees || p.should_have_fitted) && p.role != PairUse::LeftOut) && !self.marks.iter().any(|m| m.disagrees)
    }
}

/// Why nothing was adjusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAdjustment {
    /// Every scan is fixed.
    NothingMoves,
    /// No scan is fixed and no target pulls.
    NothingFixed,
    /// No scan to move overlaps with anything.
    NoLinks,
    /// The equations could not be solved.
    NoSolution,
}

/// How checked a link must be before it counts as checked.
const CHECKED: f64 = 0.05;

/// The middle of a scan in the world, and how far it reaches round it.
fn extent(station: &Station<'_>) -> (Vec3, f64) {
    let step = (station.index.points.len() / 10_000).max(1);
    let points = || station.index.points.iter().step_by(step).map(|p| station.cloud.world_point(*p));
    let Some((low, high)) = bbox(points()) else { return (station.cloud.pose().shift, 0.0) };
    let middle = (low + high) * 0.5;
    let (sum, count) = points().fold((0.0, 0usize), |(sum, count), p| (sum + (p - middle).norm2(), count + 1));
    (middle, (sum / count as f64).sqrt())
}

/// The covariance of a link in the adjustment: that of its fit and the least
/// one the caller allows, at the edge of the overlap as well as in its middle.
fn with_least(link: &PairLink, least: f64) -> Cov6 {
    let mut cov = link.covariance;
    let turn = least / link.reach.max(least);
    for (i, row) in cov.iter_mut().enumerate() {
        row[i] += if i < 3 { least * least } else { turn * turn };
    }
    cov
}

fn motion_of(motions: &[Motion], body: Option<usize>) -> Motion {
    body.map_or(Motion::NONE, |b| motions[b])
}

/// A link as it stands after the bodies moved: what is left of it.
fn left_of(link: &PairLink, a: &Motion, b: &Motion, least: f64) -> Link {
    Link {
        a: None,
        b: None,
        motion: b.inverse().after(a).after(&link.motion),
        centre: link.centre,
        reach: link.reach,
        covariance: with_least(link, least),
    }
}

/// The loose directions of a body, seen at one of its scans.
fn loose_of(cov: &Cov6, options: &AdjustOptions) -> Vec<WeakDirection> {
    let block = |at: usize| Mat3::new(std::array::from_fn(|k| cov[at + k / 3][at + k % 3]));
    let mut out = Vec::new();
    for (at, slide, limit) in [(0, true, options.fit.weak_slide_accuracy), (3, false, options.fit.weak_turn_accuracy)] {
        let (values, vectors) = sym3_eigen(&block(at));
        for (k, value) in values.iter().enumerate() {
            let accuracy = value.max(0.0).sqrt();
            if accuracy > limit {
                let direction = Vec3::new(vectors.m[k], vectors.m[3 + k], vectors.m[6 + k]);
                out.push(WeakDirection { slide, direction, accuracy, along_overlap: None });
            }
        }
    }
    out
}

/// The network of one state of the pairs.
struct Network {
    links: Vec<Link>,
    /// The pair each link is.
    of: Vec<usize>,
    /// Whether a body hangs on something fixed.
    held: Vec<bool>,
}

struct Site<'a> {
    stations: &'a [Station<'a>],
    marks: &'a [Mark],
    bodies: usize,
    left_out: &'a BTreeSet<(usize, usize)>,
    options: &'a AdjustOptions,
    base: Vec3,
    centres: Vec<Vec3>,
}

impl Site<'_> {
    fn body(&self, station: usize) -> Option<usize> {
        self.stations[station].body
    }

    fn is_left_out(&self, a: usize, b: usize) -> bool {
        self.left_out.contains(&(a.min(b), a.max(b)))
    }

    fn limits(&self, disagrees: f64) -> Limits {
        Limits {
            free_level: self.options.free_level(),
            clear_factor: self.options.clear_factor,
            disagrees,
            loose: self.options.fit.weak_slide_accuracy,
        }
    }

    fn controls(&self, held: &[bool]) -> (Vec<Control>, Vec<usize>) {
        let wanted = |m: &Mark| m.used && self.body(m.station).is_some_and(|b| held[b]);
        let control = |m: &Mark| Control {
            body: self.body(m.station),
            at: m.at - self.base,
            known: m.known - self.base,
            accuracy: m.accuracy,
        };
        self.marks.iter().enumerate().filter(|(_, m)| wanted(m)).map(|(k, m)| (control(m), k)).unzip()
    }

    fn network(&self, fits: &[PairFit]) -> Network {
        let mut links = Vec::new();
        let mut of = Vec::new();
        for (k, fit) in fits.iter().enumerate() {
            let (a, b) = (self.body(fit.a), self.body(fit.b));
            if let (Ok(link), false, false) = (&fit.outcome, a == b, self.is_left_out(fit.a, fit.b)) {
                links.push(Link {
                    a,
                    b,
                    motion: link.motion,
                    centre: link.centre,
                    reach: link.reach,
                    covariance: with_least(link, self.options.link_accuracy),
                });
                of.push(k);
            }
        }
        let ground = self.bodies;
        let ends = |l: &Link| (l.a.unwrap_or(ground), l.b.unwrap_or(ground));
        let pulled = self.marks.iter().filter(|m| m.used).filter_map(|m| self.body(m.station)).map(|b| (b, ground));
        let part = loops::parts(links.iter().map(ends).chain(pulled), self.bodies);
        let held: Vec<bool> = (0..self.bodies).map(|b| part[b] == part[ground]).collect();
        // what hangs on nothing stays out of the equations and where it is
        let keep: Vec<bool> = links.iter().map(|l| l.a.or(l.b).is_some_and(|b| held[b])).collect();
        let mut it = keep.iter();
        links.retain(|_| it.next() == Some(&true));
        let mut it = keep.iter();
        of.retain(|_| it.next() == Some(&true));
        Network { links, of, held }
    }

    /// Fits the pairs that overlap where `motions` has the scans and that are
    /// not in `fits` yet. How many are new; none when the run was stopped.
    fn look_for_pairs(&self, fits: &mut Vec<PairFit>, motions: &[Motion], watch: &Watch<'_>) -> Option<usize> {
        let options = self.options;
        let mut wanted = Vec::new();
        for i in 0..self.stations.len() {
            for j in i + 1..self.stations.len() {
                if watch.stopped() {
                    return None;
                }
                let j_to_i = motion_of(motions, self.body(i)).inverse().after(&motion_of(motions, self.body(j)));
                let known = fits.iter().position(|f| (f.a.min(f.b), f.a.max(f.b)) == (i, j));
                if let Some(k) = known {
                    // One that found nothing is tried again from elsewhere.
                    let from = if fits[k].a == i { fits[k].from } else { fits[k].from.inverse() };
                    let centre = self.stations[j].cloud.pose().shift - self.base;
                    let gone = from.inverse().after(&j_to_i).at(centre).0.norm();
                    if fits[k].outcome.is_ok() || gone <= options.fit.search_start * 0.5 {
                        continue;
                    }
                }
                let Some([share_i, share_j]) = pairs::near(&self.stations[i], &self.stations[j], &j_to_i, self.base, options) else { continue };
                if share_i.max(share_j) < options.fit.min_overlap_share {
                    continue;
                }
                // The one that lies more in the other is the one that is
                // fitted: its overlap says more.
                wanted.push(if share_j >= share_i { (i, j, j_to_i, share_j, known) } else { (j, i, j_to_i.inverse(), share_i, known) });
            }
        }
        let count = wanted.len();
        for (k, (a, b, b_to_a, near, known)) in wanted.into_iter().enumerate() {
            let part = watch.part(k as f64 / count as f64, (k + 1) as f64 / count as f64);
            let fit = pairs::fit_pair((a, &self.stations[a]), (b, &self.stations[b]), (&b_to_a, near), self.base, options, &part)?;
            match known {
                Some(at) => fits[at] = fit,
                None => fits.push(fit),
            }
        }
        Some(count)
    }
}

/// Adjust `stations`, whose bodies are numbered from 0.
///
/// `fits` holds the pairs fitted before with the same scans and settings, and
/// gets the new ones, so that a run with another choice of links is quick.
/// `left_out` names pairs of scans, the smaller number first. None when the
/// run was stopped.
pub fn adjust(
    stations: &[Station<'_>],
    marks: &[Mark],
    left_out: &BTreeSet<(usize, usize)>,
    options: &AdjustOptions,
    fits: &mut Vec<PairFit>,
    watch: &Watch<'_>,
) -> Option<Result<Adjusted, NoAdjustment>> {
    let bodies = stations.iter().filter_map(|s| s.body).max().map_or(0, |b| b + 1);
    if bodies == 0 {
        return Some(Err(NoAdjustment::NothingMoves));
    }
    if stations.iter().all(|s| s.body.is_some()) && !marks.iter().any(|m| m.used) {
        return Some(Err(NoAdjustment::NothingFixed));
    }
    let base = stations[0].cloud.pose().shift;
    let extents: Vec<(Vec3, f64)> = stations.iter().map(extent).collect();
    let centres = (0..bodies)
        .map(|b| {
            let mine: Vec<Vec3> = stations.iter().zip(&extents).filter(|(s, _)| s.body == Some(b)).map(|(_, e)| e.0 - base).collect();
            mine.iter().fold(Vec3::ZERO, |sum, c| sum + *c) / mine.len().max(1) as f64
        })
        .collect();
    let site = Site { stations, marks, bodies, left_out, options, base, centres };
    let limits = site.limits(options.disagrees);
    let mut motions = vec![Motion::NONE; bodies];
    let mut solved = None;
    // Most of the time goes into the pairs of the first round.
    let mut from = 0.0;
    for round in 0..options.rounds.max(1) {
        let to = from + (0.95 - from) * 0.8;
        let new = site.look_for_pairs(fits, &motions, &watch.part(from, to))?;
        from = to;
        if round > 0 && new == 0 {
            break;
        }
        let network = site.network(fits);
        let (controls, control_of) = site.controls(&network.held);
        if network.links.is_empty() && controls.is_empty() {
            return Some(Err(NoAdjustment::NoLinks));
        }
        let Some(solution) = solve(&site.centres, &network.links, &controls, &limits) else {
            return Some(Err(NoAdjustment::NoSolution));
        };
        motions.clone_from(&solution.motions);
        solved = Some((network, controls, control_of, solution));
    }
    let (network, controls, control_of, solution) = solved?;
    let grown = solution.spread.unwrap_or(1.0).max(1.0);

    // The pairs, each against its own best fit.
    let inside_limits = site.limits(options.inside_disagrees);
    let count = fits.len();
    let mut pairs = Vec::with_capacity(count);
    for (k, fit) in fits.iter().enumerate() {
        if watch.stopped() {
            return None;
        }
        watch.at(0.95 + 0.05 * k as f64 / count as f64);
        let (a, b) = (site.body(fit.a), site.body(fit.b));
        let (ma, mb) = (motion_of(&motions, a), motion_of(&motions, b));
        let same = a == b;
        let look = |link: &PairLink, a: &Motion, b: &Motion| -> Miss {
            let left = left_of(link, a, b, options.link_accuracy);
            solve(&[], &[left], &[], if same { &inside_limits } else { &limits }).map(|s| s.links[0]).unwrap_or_default()
        };
        let adjusted = network.of.iter().position(|of| *of == k).map(|at| solution.links[at]);
        let mut state = PairState {
            fit: k,
            a: fit.a,
            b: fit.b,
            role: PairUse::NoLink,
            before: 0.0,
            after: 0.0,
            misfit: None,
            checked: 0.0,
            ratio: 0.0,
            disagrees: false,
            should_have_fitted: fit.should_have_fitted(options),
        };
        let left_out = site.is_left_out(fit.a, fit.b);
        if let Ok(link) = &fit.outcome {
            let after = look(link, &ma, &mb);
            let miss = adjusted.unwrap_or(after);
            state.role = match adjusted {
                _ if left_out => PairUse::LeftOut,
                Some(_) => PairUse::Adjusted,
                None if same => PairUse::Inside,
                None => PairUse::HangsLoose,
            };
            state.before = look(link, &Motion::NONE, &Motion::NONE).apart;
            state.after = after.apart;
            (state.checked, state.ratio) = (miss.checked, miss.ratio);
            state.disagrees = miss.disagrees && state.role != PairUse::HangsLoose;
        } else if left_out {
            state.role = PairUse::LeftOut;
        }
        let (sa, sb) = (&stations[fit.a], &stations[fit.b]);
        let b_to_a = ma.inverse().after(&mb);
        state.misfit = misfit(
            (sb.cloud, sb.index),
            pairs::moved(sb.cloud.pose(), &b_to_a, base),
            PlacedScan { cloud: sa.cloud, index: sa.index },
            fit.outcome.as_ref().map_or(options.fit.search_start, |link| link.within),
            &options.fit,
        );
        pairs.push(state);
    }

    // Which scans are checked all the way to something fixed.
    let ground = bodies;
    let sure = network.links.iter().zip(&solution.links).filter(|(_, m)| m.checked > CHECKED);
    let sure = sure.map(|(l, _)| (l.a.unwrap_or(ground), l.b.unwrap_or(ground)));
    let pulled = controls.iter().zip(&solution.controls).filter(|(_, m)| m.checked > CHECKED);
    let part = loops::parts(sure.chain(pulled.map(|(c, _)| (c.body.unwrap_or(ground), ground))), bodies);
    let states = stations
        .iter()
        .zip(&extents)
        .map(|(station, (middle, reach))| {
            let motion = motion_of(&motions, station.body);
            let (shift, turn) = motion.at(*middle - base);
            let held = station.body.is_none_or(|b| network.held[b]);
            let known = station.body.filter(|_| held).map(|b| {
                let mut cov = carried(&solution.covariances[b], *middle - base - site.centres[b]);
                cov.iter_mut().flatten().for_each(|v| *v *= grown * grown);
                cov
            });
            StationState {
                shift,
                turn,
                moved: motion.apart(*middle - base, *reach),
                accuracy: known.map(|cov| {
                    let of = |i: usize| cov[i][i].max(0.0).sqrt();
                    PoseAccuracy { shift: [of(0), of(1), of(2)], turn: [of(3), of(4), of(5)], scale: None }
                }),
                loose: known.map(|cov| loose_of(&cov, options)).unwrap_or_default(),
                held,
                checked: station.body.is_none_or(|b| part[b] == part[ground]),
            }
        })
        .collect();

    let mark_states = marks
        .iter()
        .enumerate()
        .map(|(k, mark)| {
            let at = motion_of(&motions, site.body(mark.station)).apply(mark.at - base) + base;
            let after = at - mark.known;
            let judged = control_of.iter().position(|of| *of == k).map(|at| solution.controls[at]);
            let (ratio, disagrees) = judged.map_or_else(
                || {
                    // A check: against its own accuracy and that of its scan.
                    let ratio = after.norm() / (3f64.sqrt() * mark.accuracy);
                    (ratio, ratio > options.clear_factor && after.norm() > options.disagrees)
                },
                |m| (m.ratio, m.disagrees),
            );
            MarkState { before: mark.at - mark.known, after, ratio, disagrees }
        })
        .collect();

    let used: &[usize] = if options.free_level() { &[0, 1, 2, 3, 4, 5] } else { &[0, 1, 2, 5] };
    let loops = loops::loops(&network.links, bodies, used, limits.loose)
        .into_iter()
        .map(|closed| Loop {
            disagrees: closed.ratio > options.clear_factor && closed.shift.norm() > options.disagrees,
            pairs: closed.links.iter().map(|(link, _)| network.of[*link]).collect(),
            shift: closed.shift,
            turn: closed.turn,
            loose: closed.loose,
            ratio: closed.ratio,
        })
        .collect();

    // A wrong link inside a body bends the pairs that go out of it: none of
    // them is blamed before that one is settled.
    let bent = pairs.iter().any(|p| p.role == PairUse::Inside && p.disagrees);
    let blame = if bent { Default::default() } else { suspects::blame(&site.centres, &network.links, &controls, &limits, &solution) };
    let mut inside = Vec::new();
    for body in (0..bodies).map(Some).chain([None]) {
        let members: Vec<usize> = (0..stations.len()).filter(|&s| stations[s].body == body).collect();
        let of = |s: usize| members.iter().position(|m| *m == s);
        let (bad, good): (Vec<&PairState>, Vec<&PairState>) = pairs
            .iter()
            .filter(|p| p.role == PairUse::Inside && site.body(p.a) == body)
            .partition(|p| p.disagrees);
        let ends = |list: &[&PairState]| list.iter().filter_map(|p| Some((of(p.a)?, of(p.b)?))).collect::<Vec<_>>();
        if let Some(out) = suspects::out_of_group(members.len(), &ends(&good), &ends(&bad)) {
            inside.extend(out.into_iter().map(|m| members[m]));
        }
    }
    let suspects = Suspects {
        pairs: blame.links.iter().map(|l| network.of[*l]).collect(),
        marks: blame.controls.iter().map(|c| control_of[*c]).collect(),
        stations: (0..stations.len()).filter(|&s| stations[s].body.is_some_and(|b| blame.bodies.contains(&b))).collect(),
        inside,
    };
    watch.at(1.0);
    Some(Ok(Adjusted {
        base,
        motions,
        stations: states,
        pairs,
        marks: mark_states,
        loops,
        suspects,
        spread: solution.spread,
        redundancy: solution.redundancy,
    }))
}
