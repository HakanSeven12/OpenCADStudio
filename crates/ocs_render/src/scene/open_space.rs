//! Tells a pick in open space from one inside a closed area without building
//! the areas: a grid over the drawing, filled outwards from the pick.

use ocs_geom::geom2d::Line;

/// Cells on one side of the grid, from the number of segments in it.
const SIDE: std::ops::RangeInclusive<usize> = 64..=1024;

/// How far the free space around a pick goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// Out of the whole drawing: no closed area holds the pick.
    Outside,
    /// Out of the searched box: no closed area inside the box holds the pick.
    Box,
    /// Not known: the pick is enclosed, or the grid is too coarse to tell.
    Unknown,
}

/// The free space found around a pick, kept from one searched box to the next
/// larger one, whose cells can be too coarse for the way out from the pick.
pub(super) struct OpenSpace {
    /// Points that no segment separates from the pick.
    free: Vec<[f64; 2]>,
    /// The bounds of the whole drawing.
    bounds: ([f64; 2], [f64; 2]),
    /// Two segments nearer than this can enclose an area between them.
    pad: f64,
}

impl OpenSpace {
    /// `gap`: loose ends this near each other count as joined.
    pub(super) fn new(pick: [f64; 2], bounds: ([f64; 2], [f64; 2]), gap: f64) -> Self {
        let (min, max) = bounds;
        let far = [min, max, pick]
            .into_iter()
            .flatten()
            .fold(0.0_f64, |far, v| far.max(v.abs()));
        Self {
            free: vec![pick],
            bounds,
            // Plus what f64 can lose far from the origin.
            pad: gap + far * 1e-12,
        }
    }

    /// Follows the free space through the box `min`-`max`. `segments` must have
    /// every segment that comes into the box.
    pub(super) fn search(&mut self, min: [f64; 2], max: [f64; 2], segments: &[Line]) -> Reach {
        let side = (2 * segments.len().isqrt()).clamp(*SIDE.start(), *SIDE.end());
        let (all_min, all_max) = self.bounds;
        // Only a step past the drawing: more would make the cells coarser.
        let mut low = min;
        let mut high = max;
        // The sides of the grid with nothing of the drawing beyond them.
        let past = [0, 1].map(|axis| [min[axis] <= all_min[axis], max[axis] >= all_max[axis]]);
        for axis in 0..2 {
            let step = (all_max[axis] - all_min[axis]) / side as f64 * 2.0 + self.pad * 4.0;
            low[axis] = low[axis].max(all_min[axis] - step);
            high[axis] = high[axis].min(all_max[axis] + step);
        }
        let cell = [0, 1].map(|axis| (high[axis] - low[axis]) / side as f64);
        if !cell.iter().all(|size| size.is_finite() && *size > 0.0) {
            return Reach::Unknown;
        }
        let mut grid = Grid {
            side,
            low,
            cell,
            closed: vec![false; side * side],
        };
        for segment in segments {
            grid.close(segment, self.pad);
        }

        let mut next: Vec<usize> = Vec::new();
        for &point in &self.free {
            // A pick beyond the drawing is outside of every area.
            if (0..2).any(|axis| {
                past[axis][0] && point[axis] < low[axis]
                    || past[axis][1] && point[axis] > high[axis]
            }) {
                return Reach::Outside;
            }
            if let Some(index) = grid.index(point) {
                if !std::mem::replace(&mut grid.closed[index], true) {
                    next.push(index);
                }
            }
        }
        let mut reach = Reach::Unknown;
        let mut found = 0;
        while found < next.len() {
            let index = next[found];
            found += 1;
            let at = [index % side, index / side];
            for axis in 0..2 {
                let step = if axis == 0 { 1 } else { side };
                for (up, edge) in [(false, 0), (true, side - 1)] {
                    if at[axis] == edge {
                        if past[axis][usize::from(up)] {
                            return Reach::Outside;
                        }
                        reach = Reach::Box;
                        continue;
                    }
                    let other = if up { index + step } else { index - step };
                    if !std::mem::replace(&mut grid.closed[other], true) {
                        next.push(other);
                    }
                }
            }
        }
        // A pick in a cell with a segment may still find its way out later.
        self.free.truncate(1);
        self.free
            .extend(next.into_iter().map(|index| grid.middle(index)));
        reach
    }
}

struct Grid {
    side: usize,
    low: [f64; 2],
    cell: [f64; 2],
    /// Cells that a segment comes near, and those already reached.
    closed: Vec<bool>,
}

impl Grid {
    fn index(&self, point: [f64; 2]) -> Option<usize> {
        let at = [0, 1].map(|axis| (point[axis] - self.low[axis]) / self.cell[axis]);
        let inside = |v: f64| (0.0..self.side as f64).contains(&v);
        (inside(at[0]) && inside(at[1])).then(|| at[0] as usize + at[1] as usize * self.side)
    }

    fn middle(&self, index: usize) -> [f64; 2] {
        let at = [index % self.side, index / self.side];
        [0, 1].map(|axis| self.low[axis] + (at[axis] as f64 + 0.5) * self.cell[axis])
    }

    /// The cells along `axis` that `from`-`to` touches; `None` for none.
    fn span(&self, axis: usize, from: f64, to: f64) -> Option<(usize, usize)> {
        let at = |v: f64| ((v - self.low[axis]) / self.cell[axis]).floor();
        let (first, last) = (at(from), at(to));
        (last >= 0.0 && first < self.side as f64)
            .then(|| (first.max(0.0) as usize, (last as usize).min(self.side - 1)))
    }

    /// Closes every cell that `segment` comes within `pad` of.
    fn close(&mut self, segment: &Line, pad: f64) {
        let (mut a, mut b) = (segment.start, segment.end);
        if a[0] > b[0] {
            std::mem::swap(&mut a, &mut b);
        }
        let Some((first, last)) = self.span(0, a[0] - pad, b[0] + pad) else {
            return;
        };
        let run = b[0] - a[0];
        for column in first..=last {
            // The part of the segment over this column.
            let left = self.low[0] + column as f64 * self.cell[0] - pad;
            let right = left + self.cell[0] + 2.0 * pad;
            let at = |x: f64, end: f64| {
                let t = if run > 0.0 {
                    ((x - a[0]) / run).clamp(0.0, 1.0)
                } else {
                    end
                };
                a[1] + (b[1] - a[1]) * t
            };
            let (p, q) = (at(left, 0.0), at(right, 1.0));
            if let Some((bottom, top)) = self.span(1, p.min(q) - pad, p.max(q) + pad) {
                for row in bottom..=top {
                    self.closed[row * self.side + column] = true;
                }
            }
        }
    }
}
