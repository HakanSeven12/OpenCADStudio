//! OpenCADStudio's surface engine: the computing side of TIN and grid
//! surfaces. A surface record is read and written by the drawing codec;
//! everything worked out from a surface (its sections, where it crosses
//! another, where a batter daylights on it, overlays of several surfaces)
//! is done here, on plain points and triangles, so this crate knows nothing
//! of the drawing.

mod vector;

pub mod analysis;
pub mod build;
mod cells;
pub mod composite;
mod contour;
pub mod cut;
pub mod daylight;
pub mod definition;
pub mod fill;
pub mod intersect;
pub mod overlay;
pub mod stored;
pub mod triangulate;
pub mod volume;

#[cfg(test)]
mod clip_tests;

pub use composite::{extreme_surface, Extreme};
pub use cut::{cut_triangles, SectionPoint, TriangleCut};
pub use daylight::{batter_daylight, Batter, BatterOutcome, BatterSide, Daylight};
pub use intersect::{intersect_triangles, SurfaceCrossing, SurfaceIntersection};
pub use overlay::{clip_surface, BoundaryKind, Clip, MergeKeep};
pub use triangulate::Triangulation;
pub use vector::{Vector2, Vector3};

/// Why a surface operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub(crate) fn invalid(message: &str) -> Error {
    Error(message.into())
}

/// A triangulated surface: its points, its triangles (indices into
/// `vertices`, counter-clockwise in plan) and which triangles are drawn
/// (a hidden triangle is a hole or lies outside the surface's boundary).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tin {
    pub vertices: Vec<Vector3>,
    pub triangles: Vec<[usize; 3]>,
    pub drawn: Vec<bool>,
}

impl Tin {
    /// The drawn triangles, corner points in order.
    pub fn drawn_triangles(&self) -> Vec<[Vector3; 3]> {
        self.triangles
            .iter()
            .zip(&self.drawn)
            .filter(|(_, d)| **d)
            .map(|(t, _)| t.map(|i| self.vertices[i]))
            .collect()
    }

    /// The drawn surface made ready for many cuts (see [`TriangleCut`]).
    pub fn cutter(&self) -> Result<TriangleCut, Error> {
        TriangleCut::new(self.vertices.clone(), self.triangles.clone(), &self.drawn)
    }

    /// The section of the drawn surface along the plan polyline `line`
    /// (see [`cut_triangles`]).
    pub fn cut(&self, line: &[Vector2]) -> Result<Vec<Vec<SectionPoint>>, Error> {
        self.cutter()?.cut(line)
    }

    /// The batter from `start` along `direction` to this surface (see
    /// [`batter_daylight`]). For many batters to one surface, make the
    /// surface ready once with [`Tin::cutter`].
    pub fn batter_daylight(&self, start: Vector3, direction: Vector2, batter: &Batter) -> Result<BatterOutcome, Error> {
        batter_daylight(&self.cutter()?, start, direction, batter)
    }
}

/// Metres per drawing unit for an INSUNITS code; a unitless drawing (0)
/// and an unknown code are taken to be in metres.
pub fn metres_per_unit(insunits: i16) -> f64 {
    match insunits {
        1 => 0.0254,
        2 => 0.3048,
        3 => 1609.344,
        4 => 0.001,
        5 => 0.01,
        7 => 1000.0,
        8 => 2.54e-8,
        9 => 2.54e-5,
        10 => 0.9144,
        11 => 1e-10,
        12 => 1e-9,
        13 => 1e-6,
        14 => 0.1,
        15 => 10.0,
        16 => 100.0,
        17 => 1e9,
        18 => 1.495_978_707e11,
        19 => 9.460_730_472_580_8e15,
        20 => 3.085_677_581_491_367e16,
        21 => 1200.0 / 3937.0,
        _ => 1.0,
    }
}
