//! Clouds that hang together as another program linked them.

use glam::{DMat3, DVec3};

/// Where a cloud lies: its origin and its three axes, in drawing units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: DVec3,
    pub axes: [DVec3; 3],
}

/// Differences that come from rounding only, in drawing units and as a part of
/// the length of an axis.
const SAME_PLACE: f64 = 1e-5;
const SAME_AXIS: f64 = 1e-7;

impl Frame {
    pub fn numbers(&self) -> [f64; 12] {
        let [x, y, z] = self.axes;
        let mut out = [0.0; 12];
        for (part, v) in out.as_chunks_mut::<3>().0.iter_mut().zip([self.origin, x, y, z]) {
            part.copy_from_slice(&v.to_array());
        }
        out
    }

    pub fn from_numbers(n: &[f64; 12]) -> Self {
        let v = |k: usize| DVec3::new(n[k], n[k + 1], n[k + 2]);
        Self { origin: v(0), axes: [v(3), v(6), v(9)] }
    }

    /// How much smaller or larger the plan is than the heights.
    pub fn plan_scale(&self) -> f64 {
        let [x, y, z] = self.axes;
        let row = |k: usize| x[k] * x[k] + y[k] * y[k] + z[k] * z[k];
        let scale = (row(0) / row(2)).sqrt();
        // one that comes from rounding only is none
        if scale.is_finite() && (scale - 1.0).abs() > 1e-9 { scale } else { 1.0 }
    }

    /// Where this cloud goes when `leader`, which was linked at `linked`, lies
    /// at `now`. None when the leader has no three directions.
    pub fn along(&self, linked: &Frame, now: &Frame) -> Option<Frame> {
        let of = |f: &Frame| DMat3::from_cols(f.axes[0], f.axes[1], f.axes[2]);
        let turn = of(now) * of(linked).inverse();
        turn.is_finite().then(|| Frame {
            origin: now.origin + turn * (self.origin - linked.origin),
            axes: self.axes.map(|axis| turn * axis),
        })
    }

    pub fn is_same(&self, other: &Frame) -> bool {
        let near = |(a, b): (&DVec3, &DVec3)| (*a - *b).length() <= SAME_AXIS * a.length();
        (self.origin - other.origin).length() < SAME_PLACE && self.axes.iter().zip(&other.axes).all(near)
    }
}

/// A cloud of a group: where it was linked and where it lies now.
#[derive(Clone, Copy, Debug)]
pub struct Linked {
    pub linked: Frame,
    pub now: Frame,
}

/// Whether the clouds of a group still lie to each other as they were linked.
pub fn is_whole(clouds: &[Linked]) -> bool {
    let Some(first) = clouds.first() else { return true };
    clouds.iter().all(|c| c.linked.along(&first.linked, &first.now).is_some_and(|there| there.is_same(&c.now)))
}
