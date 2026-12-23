//! The points, their classes and a grid index for neighbour queries.

use super::params::{CellSize, Radius};
use std::fmt;

/// The LAS point classes this crate works with.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// LAS class 1, the point has not been classified yet.
    Unclassified = 1,
    /// LAS class 2, the ground.
    Ground = 2,
    /// LAS class 3, low vegetation.
    Low = 3,
    /// LAS class 4, medium vegetation.
    Medium = 4,
    /// LAS class 5, high vegetation.
    High = 5,
    /// LAS class 6, a building.
    Building = 6,
    /// LAS class 7, noise below the ground.
    LowNoise = 7,
    /// LAS class 18, noise above everything else.
    HighNoise = 18,
}

impl Class {
    /// The LAS number of the class.
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// The class with that LAS number, if this crate knows it.
    pub fn from_u8(value: u8) -> Option<Class> {
        match value {
            1 => Some(Class::Unclassified),
            2 => Some(Class::Ground),
            3 => Some(Class::Low),
            4 => Some(Class::Medium),
            5 => Some(Class::High),
            6 => Some(Class::Building),
            7 => Some(Class::LowNoise),
            18 => Some(Class::HighNoise),
            _ => None,
        }
    }

    /// A short name for reports.
    pub fn name(self) -> &'static str {
        match self {
            Class::Unclassified => "not classified",
            Class::Ground => "ground",
            Class::Low => "low vegetation",
            Class::Medium => "medium vegetation",
            Class::High => "high vegetation",
            Class::Building => "building",
            Class::LowNoise => "low noise",
            Class::HighNoise => "high noise",
        }
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (class {})", self.name(), self.as_u8())
    }
}

/// The colour of a point, when the file carries one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Colour {
    /// The red channel.
    pub r: u16,
    /// The green channel.
    pub g: u16,
    /// The blue channel.
    pub b: u16,
}

/// One measured point.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Point {
    /// The easting.
    pub e: f64,
    /// The northing.
    pub n: f64,
    /// The height above the datum.
    pub h: f64,
    /// The class of the point.
    pub class: Class,
    /// The intensity, when the file carries one.
    pub intensity: Option<f32>,
    /// The colour, when the file carries one.
    pub colour: Option<Colour>,
}

impl Point {
    /// A point without intensity and colour.
    pub fn new(e: f64, n: f64, h: f64) -> Self {
        Self {
            e,
            n,
            h,
            class: Class::Unclassified,
            intensity: None,
            colour: None,
        }
    }

    /// The same point with a class.
    pub fn classed(mut self, class: Class) -> Self {
        self.class = class;
        self
    }

    /// The same point with an intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = Some(intensity);
        self
    }

    /// The same point with a colour.
    pub fn with_colour(mut self, colour: Colour) -> Self {
        self.colour = Some(colour);
        self
    }
}

/// One class change, kept so that the work can be undone.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The place of the point in the cloud.
    pub index: usize,
    /// The class the point had.
    pub from: Class,
    /// The class the point has now.
    pub to: Class,
}

/// Put the classes back the way they were.
pub fn undo_changes(points: &mut [Point], changes: &[Change]) {
    for change in changes {
        points[change.index].class = change.from;
    }
}

/// The local origin the working coordinates are counted from.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Origin {
    /// The easting of the origin.
    pub e: f64,
    /// The northing of the origin.
    pub n: f64,
}

impl Origin {
    /// A local origin.
    pub fn new(e: f64, n: f64) -> Self {
        Self { e, n }
    }
}

/// The rectangle a cloud covers.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Bounds {
    /// The smallest easting.
    pub min_e: f64,
    /// The smallest northing.
    pub min_n: f64,
    /// The largest easting.
    pub max_e: f64,
    /// The largest northing.
    pub max_n: f64,
}

impl Bounds {
    /// The bounds of the points, if there are any.
    pub fn of_points(points: &[Point]) -> Option<Bounds> {
        let mut bounds: Option<Bounds> = None;
        for p in points {
            bounds = Some(match bounds {
                None => Bounds {
                    min_e: p.e,
                    min_n: p.n,
                    max_e: p.e,
                    max_n: p.n,
                },
                Some(b) => Bounds {
                    min_e: b.min_e.min(p.e),
                    min_n: b.min_n.min(p.n),
                    max_e: b.max_e.max(p.e),
                    max_n: b.max_n.max(p.n),
                },
            });
        }
        bounds
    }

    /// True when the position lies inside the rectangle.
    pub fn contains(&self, e: f64, n: f64) -> bool {
        e >= self.min_e && e <= self.max_e && n >= self.min_n && n <= self.max_n
    }

    /// The middle of the rectangle.
    pub fn centre(&self) -> Origin {
        Origin {
            e: (self.min_e + self.max_e) / 2.0,
            n: (self.min_n + self.max_n) / 2.0,
        }
    }
}

/// A cloud of points and the local origin its work is counted from.
#[derive(Clone, Debug)]
pub struct PointCloud {
    /// The points.
    pub points: Vec<Point>,
    /// The local origin.
    pub origin: Origin,
}

impl PointCloud {
    /// A cloud with the origin in the middle of its bounds.
    pub fn new(points: Vec<Point>) -> Self {
        let origin = Bounds::of_points(&points).map_or(Origin::new(0.0, 0.0), |b| b.centre());
        Self { points, origin }
    }

    /// A cloud with an origin the caller chooses.
    pub fn with_origin(points: Vec<Point>, origin: Origin) -> Self {
        Self { points, origin }
    }

    /// The number of points.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// True when the cloud holds no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The bounds of the cloud, if it holds points.
    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::of_points(&self.points)
    }

    /// The position of a point relative to the local origin.
    pub fn local(&self, point: &Point) -> (f64, f64) {
        (point.e - self.origin.e, point.n - self.origin.n)
    }
}

/// A grid that finds neighbours quickly.
///
/// The grid is counted from a local origin, so the numbers stay small even
/// when the cloud sits at real size coordinates such as easting 500000.
#[derive(Clone, Debug)]
pub struct GridIndex {
    cell: CellSize,
    origin: Origin,
    cols: usize,
    rows: usize,
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl GridIndex {
    /// Build the index over the points.
    pub fn build(points: &[Point], cell: CellSize, origin: Origin) -> Self {
        let mut max_e = 0.0f64;
        let mut max_n = 0.0f64;
        for p in points {
            if !p.e.is_finite() || !p.n.is_finite() {
                continue;
            }
            max_e = max_e.max((p.e - origin.e).abs());
            max_n = max_n.max((p.n - origin.n).abs());
        }
        let size = cell.get();
        let cols = ((2.0 * max_e / size).ceil() as usize) + 1;
        let rows = ((2.0 * max_n / size).ceil() as usize) + 1;
        let cells = cols * rows;

        let mut place = vec![0usize; points.len()];
        let mut counts = vec![0u32; cells];
        for (i, p) in points.iter().enumerate() {
            let (ci, cj) = Self::cell_index(p.e, p.n, origin, size, cols, rows);
            place[i] = cj * cols + ci;
            counts[place[i]] += 1;
        }

        let mut starts = vec![0u32; cells + 1];
        for i in 0..cells {
            starts[i + 1] = starts[i] + counts[i];
        }
        let mut items = vec![0u32; points.len()];
        let mut fill = starts.clone();
        for (i, cell) in place.iter().enumerate() {
            items[fill[*cell] as usize] = i as u32;
            fill[*cell] += 1;
        }

        Self {
            cell,
            origin,
            cols,
            rows,
            starts,
            items,
        }
    }

    fn cell_index(e: f64, n: f64, origin: Origin, size: f64, cols: usize, rows: usize) -> (usize, usize) {
        if !e.is_finite() || !n.is_finite() {
            return (0, 0);
        }
        let ci = (((e - origin.e) / size).floor() as i64 + (cols as i64) / 2).clamp(0, cols as i64 - 1);
        let cj = (((n - origin.n) / size).floor() as i64 + (rows as i64) / 2).clamp(0, rows as i64 - 1);
        (ci as usize, cj as usize)
    }

    /// The size of a cell.
    pub fn cell_size(&self) -> CellSize {
        self.cell
    }

    /// The local origin of the grid.
    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// The number of cells across and along the grid.
    pub fn cells(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// The rectangle the grid covers.
    pub fn extent(&self) -> (f64, f64, f64, f64) {
        let size = self.cell.get();
        let half_e = (self.cols as f64 / 2.0) * size;
        let half_n = (self.rows as f64 / 2.0) * size;
        (
            self.origin.e - half_e,
            self.origin.n - half_n,
            self.origin.e + half_e,
            self.origin.n + half_n,
        )
    }

    /// The cell a position falls in.
    pub fn cell_of(&self, e: f64, n: f64) -> (usize, usize) {
        Self::cell_index(e, n, self.origin, self.cell.get(), self.cols, self.rows)
    }

    /// The point numbers in a cell.
    pub fn cell_points(&self, ci: usize, cj: usize) -> &[u32] {
        let start = self.starts[cj * self.cols + ci] as usize;
        let end = self.starts[cj * self.cols + ci + 1] as usize;
        &self.items[start..end]
    }

    /// The points within a radius of a position.
    pub fn within_radius_at(&self, points: &[Point], e: f64, n: f64, radius: Radius) -> Vec<u32> {
        let mut out = Vec::new();
        self.within_radius_at_into(points, e, n, radius, &mut out);
        out
    }

    /// The points within a radius of a position, written into a buffer that
    /// the caller keeps for the next search.
    pub fn within_radius_at_into(
        &self,
        points: &[Point],
        e: f64,
        n: f64,
        radius: Radius,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if !e.is_finite() || !n.is_finite() {
            return;
        }
        let size = self.cell.get();
        let r = radius.get();
        let span = (r / size).ceil() as i64;
        let (ci, cj) = Self::cell_index(e, n, self.origin, size, self.cols, self.rows);
        for dj in -span..=span {
            for di in -span..=span {
                let i = ci as i64 + di;
                let j = cj as i64 + dj;
                if i < 0 || j < 0 || i >= self.cols as i64 || j >= self.rows as i64 {
                    continue;
                }
                for &idx in self.cell_points(i as usize, j as usize) {
                    let q = points[idx as usize];
                    let dx = q.e - e;
                    let dy = q.n - n;
                    if dx * dx + dy * dy <= r * r {
                        out.push(idx);
                    }
                }
            }
        }
    }

    /// The room the index takes, in bytes.
    pub fn memory_bytes(&self) -> usize {
        (self.starts.len() + self.items.len()) * std::mem::size_of::<u32>()
    }

    /// The points within a radius of a point, the point itself included.
    pub fn within_radius(&self, points: &[Point], index: usize, radius: Radius) -> Vec<u32> {
        let mut out = Vec::new();
        self.within_radius_into(points, index, radius, &mut out);
        out
    }

    /// The points within a radius of a point, written into a buffer that the
    /// caller keeps for the next search.
    pub fn within_radius_into(
        &self,
        points: &[Point],
        index: usize,
        radius: Radius,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        let p = points[index];
        self.within_radius_at_into(points, p.e, p.n, radius, out);
    }
}
