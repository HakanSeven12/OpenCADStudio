//! The volume of a pile: above the base, below it, the area of the toe and
//! the highest point.
//!
//! The volume is measured between the surface of the pile and the base,
//! with the surface engine of the program: the two surfaces are laid over
//! each other, and every triangle of the overlap is cut along the line
//! where the two meet. The part above the base is the volume of the pile,
//! the part below it is the hole under it.
//!
//! When the exact overlay does not fit (the two surfaces do not meet, for
//! instance), the volume is measured on a grid of points instead. The way
//! it was measured is said in the report.

use super::base::{Base, BaseDescription};
use super::density::BulkDensity;
use super::params::{GridSpacing, MetresPerUnit};
use super::toe::{self, Outline};
use super::Error;
use super::super::pointcloud_class::params::Radius;
use super::super::pointcloud_class::points::{Bounds, GridIndex, Point};
use ocs_tin::volume::{bounded_volume, grid_volume, volume_report, GridNodes, VolumeReport};
use ocs_tin::{Tin, Vector2, Vector3};

/// How the volume is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeMethod {
    /// The exact overlay of the two surfaces, and the grid when the
    /// overlay does not fit.
    Auto,
    /// The exact overlay of the two surfaces.
    Overlay,
    /// The volume on a grid of points.
    Grid,
}

impl VolumeMethod {
    /// The name of the way, for the report.
    pub fn name(self) -> &'static str {
        match self {
            VolumeMethod::Auto => "auto",
            VolumeMethod::Overlay => "overlay",
            VolumeMethod::Grid => "grid",
        }
    }
}

/// The way the volume of a pile was measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodUsed {
    /// The exact overlay of the surface of the pile and the base.
    Overlay,
    /// The volume on a grid of points.
    Grid,
}

impl MethodUsed {
    /// The name of the way, for the report.
    pub fn name(self) -> &'static str {
        match self {
            MethodUsed::Overlay => "overlay",
            MethodUsed::Grid => "grid",
        }
    }
}

/// The settings of the measurement of a pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeSettings {
    /// The way the volume is measured.
    pub method: VolumeMethod,
    /// How far around the toe the surface of the pile is built.
    pub context_radius: Radius,
    /// The step of the grid the volume is measured on when the exact
    /// overlay does not fit.
    pub grid_spacing: GridSpacing,
    /// How many metres one unit of the drawing is.
    pub unit: MetresPerUnit,
    /// The bulk density of the material, when the surveyor gives one.
    pub density: Option<BulkDensity>,
}

/// The highest point of a pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighPoint {
    /// The easting of the point.
    pub e: f64,
    /// The northing of the point.
    pub n: f64,
    /// The height of the point above the datum.
    pub h: f64,
    /// The height of the point above the base.
    pub above_base: f64,
}

/// What was measured of one pile.
#[derive(Clone, Debug)]
pub struct PileResult {
    /// The name of the pile.
    pub name: String,
    /// The toe of the pile: the outline where it leaves the base.
    pub toe: Outline,
    /// The base the pile stands on.
    pub base: BaseDescription,
    /// The plan area of the toe, in the units of the drawing squared.
    pub toe_area: f64,
    /// The plan area where the surface of the pile and the base meet, in
    /// the units of the drawing squared.
    pub measured_area: f64,
    /// The volume above the base, in the units of the drawing cubed.
    pub volume_above: f64,
    /// The volume below the base, in the units of the drawing cubed.
    pub volume_below: f64,
    /// The tonnes of the material, when a density is given.
    pub tonnes: Option<f64>,
    /// The highest point of the pile.
    pub highest: Option<HighPoint>,
    /// The way the volume was measured.
    pub method: MethodUsed,
    /// Whether the surface of the pile covers the whole toe.
    pub complete: bool,
}

/// The area of the overlay and the area of the toe may differ a little: the
/// overlay lays the outline on a grid of a hundredth of a millimetre.
const AREA_TOLERANCE: f64 = 1e-5;

/// Measure one pile: the volume above the base, the volume below it, the
/// area of the toe and the highest point.
///
/// The points are the ones of the cloud, the index finds them quickly, and
/// the toe is the outline of the pile.
pub fn measure(
    name: &str,
    points: &[Point],
    index: &GridIndex,
    base: &Base,
    toe: &Outline,
    settings: &VolumeSettings,
) -> Result<PileResult, Error> {
    let surface = pile_surface(points, index, toe, settings)?;
    measure_on(name, points, index, base, toe, &surface, settings)
}

/// The surface of a pile: the points inside the toe and the ground around
/// it, so that the surface reaches the base.
pub fn pile_surface(
    points: &[Point],
    index: &GridIndex,
    toe: &Outline,
    settings: &VolumeSettings,
) -> Result<Tin, Error> {
    let mut context = toe::points_inside(index, points, toe);
    context.extend(toe::points_near(index, points, toe, settings.context_radius));
    context.sort_unstable();
    context.dedup();
    let context: Vec<Point> = context.iter().map(|i| points[*i as usize]).collect();
    let Some(surface) = toe::surface_of(&context) else {
        return Err(Error("the pile has too few points to make a surface".into()));
    };
    if surface.drawn_triangles().is_empty() {
        return Err(Error("the pile has no surface of its own".into()));
    }
    Ok(surface)
}

/// Measure one pile on a surface the caller has.
///
/// A pile that is cut in two is measured on the one surface of the whole
/// pile, so that the volumes of the two halves add up to the volume of the
/// pile.
pub fn measure_on(
    name: &str,
    points: &[Point],
    index: &GridIndex,
    base: &Base,
    toe: &Outline,
    surface: &Tin,
    settings: &VolumeSettings,
) -> Result<PileResult, Error> {
    let pile = surface.drawn_triangles();
    if pile.is_empty() {
        return Err(Error("the pile has no surface of its own".into()));
    }
    let bounds = bounds_of(surface);
    let under = base.triangles(&bounds);
    if under.is_empty() {
        return Err(Error("the base has no surface of its own".into()));
    }
    let ring: Vec<Vector3> = toe
        .points()
        .iter()
        .map(|point| Vector3::new(point[0], point[1], 0.0))
        .collect();

    let (report, method) = match settings.method {
        VolumeMethod::Overlay => {
            let report = bounded_volume(&under, &pile, settings.unit.get(), &ring)
                .map_err(|error| Error(error.to_string()))?;
            (report, MethodUsed::Overlay)
        }
        VolumeMethod::Grid => {
            let report = grid_report(&under, &pile, settings.grid_spacing.get(), toe)?;
            (report, MethodUsed::Grid)
        }
        VolumeMethod::Auto => {
            match bounded_volume(&under, &pile, settings.unit.get(), &ring) {
                Ok(report) => (report, MethodUsed::Overlay),
                Err(overlay_error) => match grid_report(&under, &pile, settings.grid_spacing.get(), toe) {
                    Ok(report) => (report, MethodUsed::Grid),
                    Err(_) => return Err(Error(overlay_error.to_string())),
                },
            }
        }
    };

    let highest = highest_point(points, index, base, toe);
    Ok(PileResult {
        name: name.to_string(),
        toe: toe.clone(),
        base: base.description(),
        toe_area: toe.area(),
        measured_area: report.area,
        volume_above: report.fill,
        volume_below: report.cut,
        tonnes: settings
            .density
            .map(|density| density.tonnes(report.fill, settings.unit)),
        highest,
        method,
        complete: report.area + AREA_TOLERANCE * toe.area() >= toe.area(),
    })
}

/// The highest point of the pile: the point inside the toe that stands
/// highest above the base.
fn highest_point(
    points: &[Point],
    index: &GridIndex,
    base: &Base,
    toe: &Outline,
) -> Option<HighPoint> {
    let inside = toe::points_inside(index, points, toe);
    let inside: Vec<Point> = inside.iter().map(|i| points[*i as usize]).collect();
    let heights = base.heights_at(&inside);
    inside
        .iter()
        .zip(&heights)
        .filter_map(|(point, height)| {
            let height = (*height)?;
            Some(HighPoint {
                e: point.e,
                n: point.n,
                h: point.h,
                above_base: point.h - height,
            })
        })
        .fold(None, |best: Option<HighPoint>, point| match best {
            Some(best) if best.above_base >= point.above_base => Some(best),
            _ => Some(point),
        })
}

/// The volume on a grid of points: the cells inside the toe are measured
/// and the volume of every cell is taken apart where the two surfaces meet.
fn grid_report(
    under: &[[Vector3; 3]],
    pile: &[[Vector3; 3]],
    spacing: f64,
    toe: &Outline,
) -> Result<VolumeReport, Error> {
    let grid = grid_volume(
        under.to_vec(),
        pile.to_vec(),
        Vector2::new(spacing, spacing),
        0.0,
    )
    .map_err(|error| Error(error.to_string()))?;
    let mut triangles = Vec::new();
    for (column, (first, values)) in grid.columns.iter().enumerate() {
        for row in 0..values.len().saturating_sub(1) {
            let j = first + row as i32;
            let (Some(south_west), Some(north_west)) = (values[row], values[row + 1]) else {
                continue;
            };
            let (Some(south_east), Some(north_east)) =
                (node_at(&grid, column + 1, j), node_at(&grid, column + 1, j + 1))
            else {
                continue;
            };
            let x0 = (grid.first_column + column as i32) as f64 * spacing;
            let x1 = x0 + spacing;
            // a row is counted from the origin, not from the first row
            let y0 = j as f64 * spacing;
            let y1 = y0 + spacing;
            // Only the cells inside the toe are measured.
            if !toe.contains((x0 + x1) / 2.0, (y0 + y1) / 2.0) {
                continue;
            }
            let corner = |x: f64, y: f64, depth: f64| Vector3::new(x, y, depth);
            triangles.push([
                corner(x0, y0, south_west),
                corner(x1, y0, south_east),
                corner(x1, y1, north_east),
            ]);
            triangles.push([
                corner(x0, y0, south_west),
                corner(x1, y1, north_east),
                corner(x0, y1, north_west),
            ]);
        }
    }
    if triangles.is_empty() {
        return Err(Error("the grid holds no cell inside the toe".into()));
    }
    Ok(volume_report(triangles))
}

/// The depth of the grid at a column and a row.
fn node_at(grid: &GridNodes, column: usize, row: i32) -> Option<f64> {
    let (first, values) = grid.columns.get(column)?;
    if row < *first {
        return None;
    }
    values.get((row - *first) as usize).copied().flatten()
}

/// The rectangle a surface covers.
fn bounds_of(surface: &ocs_tin::Tin) -> Bounds {
    let mut bounds: Option<Bounds> = None;
    for vertex in &surface.vertices {
        bounds = Some(match bounds {
            None => Bounds {
                min_e: vertex.x,
                min_n: vertex.y,
                max_e: vertex.x,
                max_n: vertex.y,
            },
            Some(bounds) => Bounds {
                min_e: bounds.min_e.min(vertex.x),
                min_n: bounds.min_n.min(vertex.y),
                max_e: bounds.max_e.max(vertex.x),
                max_n: bounds.max_n.max(vertex.y),
            },
        });
    }
    bounds.unwrap_or(Bounds {
        min_e: 0.0,
        min_n: 0.0,
        max_e: 0.0,
        max_n: 0.0,
    })
}
