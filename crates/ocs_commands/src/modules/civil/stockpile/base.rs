//! The base a pile stands on.
//!
//! Three kinds, chosen by the surveyor: a flat level, a plane fitted
//! through the toe, or a surface the surveyor gives (an earlier survey of
//! the bare yard).
//!
//! The base is the only thing the height of a point is measured from, so
//! the toe and the volume of every pile depend on it.

use super::Error;
use super::super::pointcloud_class::points::{Bounds, Point};
use ocs_tin::definition::{TinDefinition, TinOperation};
use ocs_tin::{Tin, Vector3};

/// The kind of base a pile stands on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BaseKind {
    /// A flat level.
    Flat,
    /// A plane through the toe.
    Plane,
    /// A surface the surveyor gives.
    Surface,
}

impl BaseKind {
    /// The name of the kind, for the report.
    pub fn name(self) -> &'static str {
        match self {
            BaseKind::Flat => "flat",
            BaseKind::Plane => "plane",
            BaseKind::Surface => "surface",
        }
    }
}

/// What the base is, for the report.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseDescription {
    /// The kind of the base.
    pub kind: BaseKind,
    /// The level of the base at its centre.
    pub level: Option<f64>,
    /// The fall of the base to the east, a rise over a run.
    pub slope_east: Option<f64>,
    /// The fall of the base to the north, a rise over a run.
    pub slope_north: Option<f64>,
    /// The place the level belongs to.
    pub centre: Option<[f64; 2]>,
}

/// The base a pile stands on.
#[derive(Clone, Debug)]
pub enum Base {
    /// A flat level.
    Flat {
        /// The level of the base.
        level: f64,
    },
    /// A plane through the toe.
    Plane {
        /// The place the level belongs to.
        centre: [f64; 2],
        /// The level of the base at that place.
        level: f64,
        /// The fall of the base to the east, a rise over a run.
        slope_east: f64,
        /// The fall of the base to the north, a rise over a run.
        slope_north: f64,
    },
    /// A surface the surveyor gives.
    Surface {
        /// The surface, as a triangulation of the points it was given.
        tin: Tin,
    },
}

impl Base {
    /// A base of a flat level.
    pub fn flat(level: f64) -> Self {
        Base::Flat { level }
    }

    /// A base of a plane, the given level high at the given centre.
    pub fn plane(centre: [f64; 2], level: f64, slope_east: f64, slope_north: f64) -> Self {
        Base::Plane {
            centre,
            level,
            slope_east,
            slope_north,
        }
    }

    /// A base of a surface, made from the points the surveyor gives.
    pub fn surface(points: Vec<Point>) -> Result<Self, Error> {
        let given: Vec<Vector3> = points.iter().map(|p| Vector3::new(p.e, p.n, p.h)).collect();
        let definitions = [TinDefinition {
            operation: TinOperation::AddPoints(given),
        }];
        let Some((triangulation, hidden)) = ocs_tin::build::build(&definitions) else {
            return Err(Error(
                "the surface needs points enough to make a triangulation of its own".into(),
            ));
        };
        let tin = Tin {
            vertices: triangulation.vertices,
            triangles: triangulation.triangles,
            drawn: hidden.iter().map(|h| !h).collect(),
        };
        if tin.drawn_triangles().is_empty() {
            return Err(Error("the surface has no triangle of its own".into()));
        }
        Ok(Base::Surface { tin })
    }

    /// A base of a plane fitted by least squares through the given points,
    /// the level of it at the given centre.
    ///
    /// The points are the ones the surveyor chooses: the ground at the
    /// toe of the pile, when the base is fitted through the toe.
    pub fn fit_plane_through(points: &[Point], centre: [f64; 2]) -> Result<Self, Error> {
        if points.len() < 3 {
            return Err(Error("a plane needs three points at least".into()));
        }
        let xyz: Vec<[f64; 3]> = points.iter().map(|p| [p.e, p.n, p.h]).collect();
        let Some(plane) = super::super::pointcloud_class::plane::fit_plane(&xyz) else {
            return Err(Error("the points do not lie on one plane".into()));
        };
        let (nx, ny, nz) = (plane.normal[0], plane.normal[1], plane.normal[2]);
        if nz.abs() < 1e-12 {
            return Err(Error("the points stand upright, so they give no base".into()));
        }
        // The plane is n . (p - origin) = 0, so the height falls to the east
        // by nx / nz and to the north by ny / nz.
        let slope_east = -nx / nz;
        let slope_north = -ny / nz;
        let level = plane.origin[2]
            + slope_east * (centre[0] - plane.origin[0])
            + slope_north * (centre[1] - plane.origin[1]);
        Ok(Base::Plane {
            centre,
            level,
            slope_east,
            slope_north,
        })
    }

    /// The height of the base at a place, when the base reaches there.
    pub fn height_at(&self, e: f64, n: f64) -> Option<f64> {
        match self {
            Base::Flat { level } => Some(*level),
            Base::Plane {
                centre,
                level,
                slope_east,
                slope_north,
            } => Some(level + slope_east * (e - centre[0]) + slope_north * (n - centre[1])),
            Base::Surface { tin } => tin.elevations().at(e, n),
        }
    }

    /// The heights of the base at a list of places.
    pub fn heights_at(&self, points: &[Point]) -> Vec<Option<f64>> {
        let places: Vec<(f64, f64)> = points.iter().map(|p| (p.e, p.n)).collect();
        self.heights_of(&places)
    }

    /// The kind of the base.
    pub fn kind(&self) -> BaseKind {
        match self {
            Base::Flat { .. } => BaseKind::Flat,
            Base::Plane { .. } => BaseKind::Plane,
            Base::Surface { .. } => BaseKind::Surface,
        }
    }

    /// The level of the base at its centre.
    pub fn level(&self) -> Option<f64> {
        match self {
            Base::Flat { level } => Some(*level),
            Base::Plane { level, .. } => Some(*level),
            Base::Surface { .. } => None,
        }
    }

    /// The fall of the base to the east, a rise over a run.
    pub fn slope_east(&self) -> Option<f64> {
        match self {
            Base::Plane { slope_east, .. } => Some(*slope_east),
            _ => None,
        }
    }

    /// The fall of the base to the north, a rise over a run.
    pub fn slope_north(&self) -> Option<f64> {
        match self {
            Base::Plane { slope_north, .. } => Some(*slope_north),
            _ => None,
        }
    }

    /// What the base is, for the report.
    pub fn description(&self) -> BaseDescription {
        BaseDescription {
            kind: self.kind(),
            level: self.level(),
            slope_east: self.slope_east(),
            slope_north: self.slope_north(),
            centre: match self {
                Base::Plane { centre, .. } => Some(*centre),
                _ => None,
            },
        }
    }

    /// The base as a surface of triangles over the given rectangle. A flat
    /// base and a plane are the rectangle itself, a given surface is its
    /// own triangles.
    pub fn triangles(&self, bounds: &Bounds) -> Vec<[Vector3; 3]> {
        match self {
            Base::Flat { level } => rectangle(bounds, |_, _| *level),
            Base::Plane { .. } => rectangle(bounds, |e, n| self.height_at(e, n).unwrap_or_default()),
            Base::Surface { tin } => tin.drawn_triangles(),
        }
    }

    /// The given surface with the height of the base taken off every point.
    /// The heights of the points above the base are then the heights of the
    /// surface itself.
    pub fn shifted(&self, surface: &Tin) -> Tin {
        let places: Vec<(f64, f64)> = surface.vertices.iter().map(|v| (v.x, v.y)).collect();
        let heights = self.heights_of(&places);
        let vertices = surface
            .vertices
            .iter()
            .zip(&heights)
            .map(|(v, height)| match height {
                Some(height) => Vector3::new(v.x, v.y, v.z - height),
                None => *v,
            })
            .collect();
        Tin {
            vertices,
            triangles: surface.triangles.clone(),
            drawn: surface.drawn.clone(),
        }
    }

    /// The heights of the base at a list of places, in one pass over the
    /// surface when the base is a given one.
    fn heights_of(&self, places: &[(f64, f64)]) -> Vec<Option<f64>> {
        match self {
            Base::Surface { tin } => {
                let elevations = tin.elevations();
                places.iter().map(|(e, n)| elevations.at(*e, *n)).collect()
            }
            _ => places.iter().map(|(e, n)| self.height_at(*e, *n)).collect(),
        }
    }
}

/// A rectangle of the base, as two triangles.
fn rectangle(bounds: &Bounds, height: impl Fn(f64, f64) -> f64) -> Vec<[Vector3; 3]> {
    let (e0, n0, e1, n1) = (
        bounds.min_e,
        bounds.min_n,
        bounds.max_e,
        bounds.max_n,
    );
    let corner = |e: f64, n: f64| Vector3::new(e, n, height(e, n));
    vec![
        [corner(e0, n0), corner(e1, n0), corner(e1, n1)],
        [corner(e0, n0), corner(e1, n1), corner(e0, n1)],
    ]
}
