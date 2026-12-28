//! How far the points of a cloud are from faces ([`Faces`]): square to the
//! faces, or straight up.
//!
//! A cloud can have tens of millions of points, so nothing is kept for each of
//! them but its answer, four bytes.

use rayon::prelude::*;

use crate::faces::{Faces, Place};
use crate::math::Vec3;
use crate::watch::Watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// To the nearest place on the faces.
    Square,
    /// Straight up or down.
    Height,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompareOptions {
    pub way: Way,
    /// A point farther away than this is not measured.
    pub most: f64,
}

/// Why a point has no distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The cloud does not show it: cropped, or its scan is turned off.
    NotShown,
    /// Farther away than the greatest distance.
    Far,
    /// Beside the faces: past their edge, or over a hole.
    Outside,
}

impl Why {
    pub const ALL: [Why; 3] = [Why::NotShown, Why::Far, Why::Outside];
}

/// The answer for one point: its distance, positive in front of the faces, or
/// why it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value(u32);

impl Value {
    /// The bits of a number that is none, with room for the reason.
    const NONE: u32 = 0x7fc0_0000;

    pub fn of(distance: f64) -> Value {
        Value((distance as f32).to_bits())
    }

    pub fn none(why: Why) -> Value {
        Value(Value::NONE + why as u32)
    }

    pub fn get(self) -> Result<f64, Why> {
        match self.0.checked_sub(Value::NONE).and_then(|k| Why::ALL.get(k as usize)) {
            Some(why) => Err(*why),
            None => Ok(f64::from(f32::from_bits(self.0))),
        }
    }
}

/// How many points are worked between two looks at the Cancel flag: a step of
/// the work, not a value of a cloud.
const BLOCK: usize = 1 << 20;

/// How many points one thread takes at a time.
const SHARE: usize = 1 << 13;

/// Works `count` answers out in blocks. None when the user stopped it.
fn in_blocks(count: usize, empty: Value, watch: &Watch<'_>, one: impl Fn(usize) -> Value + Sync) -> Option<Vec<Value>> {
    let mut out = vec![empty; count];
    for (b, block) in out.chunks_mut(BLOCK).enumerate() {
        if watch.stopped() {
            return None;
        }
        block.par_chunks_mut(SHARE).enumerate().for_each(|(s, share)| {
            if watch.stopped() {
                return;
            }
            for (k, value) in share.iter_mut().enumerate() {
                *value = one(b * BLOCK + s * SHARE + k);
            }
        });
        watch.at(((b + 1) * BLOCK).min(count) as f64 / count as f64);
    }
    (!watch.stopped()).then_some(out)
}

struct Measure<'a> {
    faces: &'a Faces,
    options: &'a CompareOptions,
}

impl Measure<'_> {
    fn within(&self, place: Place) -> Value {
        if place.beside {
            Value::none(Why::Outside)
        } else if place.distance > self.options.most {
            Value::none(Why::Far)
        } else {
            Value::of(place.signed())
        }
    }

    fn square(&self, p: Vec3) -> Value {
        // Beside the faces or too far away: the place found says which, so the
        // search goes on without a limit when nothing is near.
        let place = self.faces.nearest(p, self.options.most).or_else(|| self.faces.nearest(p, f64::INFINITY));
        place.map_or(Value::none(Why::Outside), |place| self.within(place))
    }

    fn height(&self, p: Vec3) -> Value {
        self.faces.along(p, Vec3::new(0.0, 0.0, 1.0)).map_or(Value::none(Why::Outside), |place| self.within(place))
    }
}

/// Measures the `count` points of a cloud; `point` gives each one where it is
/// placed, and none for one the cloud does not show. None when the user stopped
/// it.
pub fn compare(count: usize, point: impl Fn(usize) -> Option<Vec3> + Sync, faces: &Faces, options: &CompareOptions, watch: &Watch<'_>) -> Option<Vec<Value>> {
    let measure = Measure { faces, options };
    let hidden = Value::none(Why::NotShown);
    // a point that is not a number is nowhere
    in_blocks(count, hidden, watch, |i| match (point(i).filter(|p| p.is_finite()), options.way) {
        (None, _) => hidden,
        (Some(p), Way::Height) => measure.height(p),
        (Some(p), Way::Square) => measure.square(p),
    })
}
