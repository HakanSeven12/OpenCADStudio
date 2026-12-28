//! Other places where a scan could fit nearly as well.
//!
//! A bridge is the same from beam to beam, a room the same turned half round.
//! A fit started one beam along rests one beam along, and all its numbers are
//! good. So the program looks for the other places itself, fits the scan at
//! each of them and compares (see `fine_fit::fit`).
//!
//! The turns come from the directions the upright surfaces face, the
//! distances from sliding the scan over the placed scans in steps. Nothing is
//! assumed about how far apart beams or bays are.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};

use rayon::prelude::*;

use crate::cloud::{thin_indices, Cloud, CloudIndex, Pose};
use crate::fine_fit::PlacedScan;
use crate::math::{Mat3, Vec3};
use crate::watch::Watch;

/// The settings of the search for other places, and of the comparison.
#[derive(Clone, Copy, Debug)]
pub struct OtherPositionsOptions {
    /// How far from the place of the fit to look, in plan, in metres. It has
    /// to be more than the longest distance the site repeats at.
    pub reach: f64,
    /// The step of the search in metres. It must be less than the smallest
    /// thing that gives a place away, and the fine fit has to be able to
    /// start this far out.
    pub step: f64,
    /// How many points of the scan are used to look for places.
    pub sample: usize,
    /// Two places closer than this, in metres, and turned less than
    /// `same_turn`, in radians, are the same place.
    pub same_place: f64,
    pub same_turn: f64,
    /// The most places that are fitted: the time grows with every one.
    pub max_tries: usize,
    /// How much overlap another place needs before it is compared, as a part
    /// of the overlap at the place of the fit. Never more than the fit itself
    /// needs. Held to the limit of the fit alone, a wrong place that just
    /// reaches it would stand there without its rivals that just do not.
    pub rival_share: f64,
    /// How much of what the scanners measured has to speak against a place
    /// before it is clearly worse than another, as a share: the points that
    /// stand in air the other scanner looked through, and do not when the
    /// scan is put at the other place.
    pub clear_share: f64,
    /// And how many times more than speaks against the other place.
    pub clear_times: f64,
    /// So many of the biggest things in the air do not count, because they
    /// can have moved between the scans. One thing that moved is there twice,
    /// once for each scan, so 2 allows for one car. Only when it is known
    /// that nothing moved, came or left can it be 0, and then more places can
    /// be told apart. If one car did come after all, a wrong place can be
    /// found: that happened in the tables.
    pub leave_out: usize,
    /// Points closer together than this belong to one thing, in metres.
    pub thing_gap: f64,
    /// How well the picks put the scan, in metres. When the scans cannot tell
    /// places apart and only one of them lies this close to the picks, the
    /// answer names it. None says nothing about the picks.
    pub pick_accuracy: Option<f64>,
}

/// A quick hash for the numbers of the cells: they need no protection.
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }
    fn write_u64(&mut self, v: u64) {
        let mixed = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }
}

type Cells = HashMap<u64, u16, BuildHasherDefault<CellHasher>>;

/// The number of a cell. The parts are small once the origin is near.
fn cell_number(x: i64, y: i64, z: i64) -> u64 {
    const HALF: i64 = 1 << 20;
    (((x + HALF) as u64) << 42) | (((y + HALF) as u64) << 21) | (z + HALF) as u64
}

/// The upright surfaces are sorted by the way they face, in this many parts
/// of the circle.
const FACINGS: usize = 12;
/// The angle the directions are counted in when looking for turns.
const TURN_CELLS: usize = 360;

/// Is this the normal of an upright surface?
fn upright(n: Vec3) -> bool {
    n.z.abs() < std::f64::consts::FRAC_1_SQRT_2
}

/// The part of the circle an upright normal faces.
fn facing(n: Vec3, parts: usize) -> usize {
    let turn = (n.y.atan2(n.x) / TAU).rem_euclid(1.0);
    ((turn * parts as f64) as usize).min(parts - 1)
}

/// The bit of the way a surface faces, and the bits it may be matched to: the
/// same way or one part to either side.
fn facing_bits(n: Vec3, sided: bool) -> (u16, u16) {
    let one = |n: Vec3| -> (u16, u16) {
        if upright(n) {
            let k = facing(n, FACINGS);
            let near = (1 << ((k + 1) % FACINGS)) | (1 << ((k + FACINGS - 1) % FACINGS));
            (1 << k, (1 << k) | near)
        } else {
            let bit = 1 << (FACINGS + usize::from(n.z > 0.0));
            (bit, bit)
        }
    };
    let (bit, near) = one(n);
    if sided {
        (bit, near)
    } else {
        (bit, near | one(-n).1)
    }
}

/// A thinned copy of a scan with its normals, as `place` puts it.
fn surface(index: &CloudIndex, spacing: f64, place: impl Fn(Vec3) -> Vec3, turn: Mat3) -> Vec<(Vec3, Vec3)> {
    thin_indices(&index.points, spacing)
        .into_iter()
        .filter_map(|i| {
            let n = index.normal(i).filter(|n| n.norm2() > 0.25)?;
            Some((place(index.points[i as usize]), turn.mul_vec(n)))
        })
        .collect()
}

/// The turns that put upright surfaces on upright surfaces: the peaks when the
/// directions of one scan are turned over those of the other, and always the
/// quarter and half turns.
fn turns(scan: &[(Vec3, Vec3)], placed: &[(Vec3, Vec3)], sided: bool, same_turn: f64) -> Vec<f64> {
    let count = |points: &[(Vec3, Vec3)]| {
        let mut out = vec![0.0; TURN_CELLS];
        for (_, n) in points.iter().filter(|(_, n)| upright(*n)) {
            out[facing(*n, TURN_CELLS)] += 1.0;
            if !sided {
                out[facing(-*n, TURN_CELLS)] += 1.0;
            }
        }
        out
    };
    let (a, b) = (count(scan), count(placed));
    let score: Vec<f64> = (0..TURN_CELLS)
        .map(|k| (0..TURN_CELLS).map(|i| a[i] * (b[(i + k) % TURN_CELLS])).sum())
        .collect();
    let mean = score.iter().sum::<f64>() / TURN_CELLS as f64;
    let cell = TAU / TURN_CELLS as f64;
    // a peak is the highest within half of one part of the circle, and higher
    // than round piers, which face every way, make it everywhere
    let wide = (TURN_CELLS / FACINGS / 2).max((same_turn / cell).ceil() as usize);
    let mut out = vec![0.0, FRAC_PI_2, PI, -FRAC_PI_2];
    let mut peaks: Vec<usize> = (0..TURN_CELLS)
        .filter(|&k| {
            score[k] > mean
                && (1..=wide).all(|d| {
                    score[k] > score[(k + d) % TURN_CELLS]
                        && score[k] >= score[(k + TURN_CELLS - d) % TURN_CELLS]
                })
        })
        .collect();
    peaks.sort_by(|p, q| score[*q].total_cmp(&score[*p]));
    for k in peaks {
        let turn = k as f64 * cell;
        let near = |other: &f64| ((turn - other + PI).rem_euclid(TAU) - PI).abs() < wide as f64 * cell;
        if !out.iter().any(near) {
            out.push(turn);
        }
    }
    out
}

/// A place worth fitting.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub pose: Pose,
    /// How far its rough score stands out above the places round it.
    stands_out: f64,
}

/// Look for other places the scan could fit, the most likely first. None when
/// the run was stopped.
///
/// `held` takes the loose directions out of a move: a place that differs only
/// along those is not another place.
pub(crate) fn other_places(
    (scan, scan_index): (&Cloud, &CloudIndex),
    targets: &[PlacedScan<'_>],
    pose: Pose,
    scale: f64,
    held: &dyn Fn(Vec3) -> Vec3,
    options: &OtherPositionsOptions,
    watch: &Watch<'_>,
) -> Option<Vec<Place>> {
    let step = options.step;
    // everything is seen from the place of the fit, so the numbers stay small
    let here = pose.shift;
    let sided = scan.scanner_known() && targets.iter().all(|t| t.cloud.scanner_known());
    let scale_plan = |v: Vec3| Vec3::new(v.x * scale, v.y * scale, v.z);
    let mut points = surface(
        scan_index,
        step,
        |p| scale_plan(pose.rotation.mul_vec(p - scan.origin())),
        pose.rotation,
    );
    let mut placed = Vec::new();
    for t in targets {
        placed.extend(surface(t.index, step, |p| t.cloud.world_point(p) - here, t.cloud.pose().rotation));
    }
    if watch.stopped() {
        return None;
    }
    let all_turns = turns(&points, &placed, sided, options.same_turn);
    // evenly over the thinned scan, so every surface keeps its part
    let every = points.len().div_ceil(options.sample.max(1)).max(1);
    points = points.into_iter().step_by(every).collect();
    let cell = |v: f64| (v / step).floor() as i64;
    let mut cells = Cells::default();
    for (p, n) in &placed {
        let bits = facing_bits(*n, sided).1;
        let (x, y, z) = (cell(p.x), cell(p.y), cell(p.z));
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    *cells.entry(cell_number(x + dx, y + dy, z + dz)).or_insert(0) |= bits;
                }
            }
        }
    }
    let far = (options.reach / step).ceil() as i64;
    let side = (2 * far + 1) as usize;
    let mut found: Vec<Place> = Vec::new();
    for turn in all_turns {
        let rotation = Mat3::rot_z(turn);
        let turned: Vec<(i64, i64, i64, u16)> = points
            .iter()
            .map(|(p, n)| {
                let q = rotation.mul_vec(*p);
                (cell(q.x), cell(q.y), cell(q.z), facing_bits(rotation.mul_vec(*n), sided).0)
            })
            .collect();
        let score: Vec<u32> = (0..side * side)
            .into_par_iter()
            .map(|k| {
                let (i, j) = ((k % side) as i64 - far, (k / side) as i64 - far);
                if i * i + j * j > far * far {
                    return 0;
                }
                turned
                    .iter()
                    .filter(|(x, y, z, bit)| {
                        cells.get(&cell_number(x + i, y + j, *z)).is_some_and(|b| b & bit != 0)
                    })
                    .count() as u32
            })
            .collect();
        if watch.stopped() {
            return None;
        }
        let near = (options.same_place / step).ceil() as i64;
        for j in -far..=far {
            for i in -far..=far {
                let at = |i: i64, j: i64| -> u32 {
                    if i.abs() > far || j.abs() > far {
                        0
                    } else {
                        score[((j + far) as usize) * side + (i + far) as usize]
                    }
                };
                let own = at(i, j);
                let shift = Vec3::new(i as f64 * step, j as f64 * step, 0.0);
                if own == 0 || (turn == 0.0 && held(shift).norm() < options.same_place) {
                    continue;
                }
                // the highest round here; of places that score the same the
                // one nearest to the fit is taken
                let (mut top, mut sum, mut count) = (true, 0u64, 0u64);
                'round: for dj in -near..=near {
                    for di in -near..=near {
                        if di == 0 && dj == 0 {
                            continue;
                        }
                        let other = at(i + di, j + dj);
                        let key = |i: i64, j: i64| (i * i + j * j, i, j);
                        if other > own || (other == own && key(i + di, j + dj) < key(i, j)) {
                            top = false;
                            break 'round;
                        }
                        sum += u64::from(other);
                        count += 1;
                    }
                }
                if top {
                    found.push(Place {
                        pose: Pose { rotation: rotation.mul(&pose.rotation), shift: here + shift },
                        stands_out: f64::from(own) - sum as f64 / count.max(1) as f64,
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| b.stands_out.total_cmp(&a.stands_out));
    found.truncate(options.max_tries);
    Some(found)
}
