//! A height grid built from the ground points.

use super::params::CellSize;
use super::points::{Bounds, Origin, Point};

/// A grid of ground heights.
///
/// Every cell holds the mean height of the ground points that fall in it.
/// A position between four cells gets the four heights blended together.
/// A cell without ground points is left empty and is skipped when the heights
/// are blended.
#[derive(Clone, Debug)]
pub struct GroundSurface {
    cell: CellSize,
    origin: Origin,
    cols: usize,
    rows: usize,
    heights: Vec<f64>,
}

impl GroundSurface {
    /// Build the surface from the ground points.
    pub fn from_ground_points(points: &[Point], cell: CellSize) -> Self {
        let origin = Bounds::of_points(points).map_or(Origin::new(0.0, 0.0), |b| b.centre());
        let mut max_e = 0.0f64;
        let mut max_n = 0.0f64;
        for p in points {
            if !is_finite_point(p) {
                continue;
            }
            max_e = max_e.max((p.e - origin.e).abs());
            max_n = max_n.max((p.n - origin.n).abs());
        }
        let size = cell.get();
        let cols = ((2.0 * max_e / size).ceil() as usize) + 2;
        let rows = ((2.0 * max_n / size).ceil() as usize) + 2;

        let mut sums = vec![0.0f64; cols * rows];
        let mut counts = vec![0u32; cols * rows];
        for p in points {
            if !is_finite_point(p) {
                continue;
            }
            let ci = self_index(p.e, origin.e, size, cols);
            let cj = self_index(p.n, origin.n, size, rows);
            sums[cj * cols + ci] += p.h;
            counts[cj * cols + ci] += 1;
        }
        let mut heights = vec![f64::NAN; cols * rows];
        for i in 0..heights.len() {
            if counts[i] > 0 {
                heights[i] = sums[i] / counts[i] as f64;
            }
        }

        Self {
            cell,
            origin,
            cols,
            rows,
            heights,
        }
    }

    fn height_of_cell(&self, i: i64, j: i64) -> Option<f64> {
        if i < 0 || j < 0 || i >= self.cols as i64 || j >= self.rows as i64 {
            return None;
        }
        let h = self.heights[j as usize * self.cols + i as usize];
        if h.is_finite() {
            Some(h)
        } else {
            None
        }
    }

    /// The ground height at a position, if the grid knows it.
    pub fn height_at(&self, e: f64, n: f64) -> Option<f64> {
        if !e.is_finite() || !n.is_finite() {
            return None;
        }
        let size = self.cell.get();
        let fx = (e - self.origin.e) / size + (self.cols as f64) / 2.0 - 0.5;
        let fy = (n - self.origin.n) / size + (self.rows as f64) / 2.0 - 0.5;
        let i0 = fx.floor() as i64;
        let j0 = fy.floor() as i64;
        let tx = fx - i0 as f64;
        let ty = fy - j0 as f64;

        let mut sum = 0.0f64;
        let mut weight = 0.0f64;
        for (di, dj, w) in [
            (0i64, 0i64, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            if let Some(h) = self.height_of_cell(i0 + di, j0 + dj) {
                sum += h * w;
                weight += w;
            }
        }
        if weight <= 0.0 {
            None
        } else {
            Some(sum / weight)
        }
    }

    /// The slope of the surface at a position, in degrees.
    pub fn slope_at(&self, e: f64, n: f64) -> Option<f64> {
        let size = self.cell.get();
        let h = self.height_at(e, n)?;
        let east = self.height_at(e + size, n)?;
        let north = self.height_at(e, n + size)?;
        let dz_e = (east - h) / size;
        let dz_n = (north - h) / size;
        let grade = (dz_e * dz_e + dz_n * dz_n).sqrt();
        Some(grade.atan().to_degrees())
    }

    /// Fill the cells that hold no height.
    ///
    /// A cell without ground points has no height of its own. The cloth
    /// bridges such a hole, so the height of the cloth can be used to fill
    /// it: the ground under a building is then at the level of the ground
    /// beside it.
    pub fn fill_missing(&mut self, height_at: impl Fn(f64, f64) -> Option<f64>) {
        for j in 0..self.rows {
            for i in 0..self.cols {
                if self.heights[j * self.cols + i].is_finite() {
                    continue;
                }
                let (e, n) = self.cell_centre(i, j);
                if let Some(h) = height_at(e, n) {
                    if h.is_finite() {
                        self.heights[j * self.cols + i] = h;
                    }
                }
            }
        }
    }

    /// The size of a cell.
    pub fn cell_size(&self) -> CellSize {
        self.cell
    }

    /// The number of cells across and along the grid.
    pub fn cells(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// The number of cells that hold a height.
    pub fn filled_cells(&self) -> usize {
        self.heights.iter().filter(|h| h.is_finite()).count()
    }

    /// The middle of a cell in the ground plane.
    pub fn cell_centre(&self, i: usize, j: usize) -> (f64, f64) {
        let size = self.cell.get();
        (
            self.origin.e + (i as f64 - self.cols as f64 / 2.0 + 0.5) * size,
            self.origin.n + (j as f64 - self.rows as f64 / 2.0 + 0.5) * size,
        )
    }

    /// The room the grid takes, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.heights.len() * std::mem::size_of::<f64>()
    }

    /// The height of a cell, if it holds one.
    pub fn cell_height(&self, i: usize, j: usize) -> Option<f64> {
        let height = self.heights[j * self.cols + i];
        if height.is_finite() {
            Some(height)
        } else {
            None
        }
    }
}

/// True when the point can be used in a grid.
fn is_finite_point(p: &Point) -> bool {
    p.e.is_finite() && p.n.is_finite() && p.h.is_finite()
}

/// The cell a coordinate falls in, counted from the origin.
fn self_index(value: f64, origin: f64, size: f64, count: usize) -> usize {
    let i = ((value - origin) / size).floor() as i64 + (count as i64) / 2;
    i.clamp(0, count as i64 - 1) as usize
}
