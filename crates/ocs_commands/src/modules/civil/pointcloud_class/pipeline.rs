//! The usual order of work, from a raw cloud to a classified cloud.

use super::buildings::{self, BuildingSettings};
use super::csf::{self, ClothSettings};
use super::height_above_ground::{self, HeightBands};
use super::noise::{self, NoiseSettings};
use super::params::CellSize;
use super::points::{Change, Class, GridIndex, Point, PointCloud};
use super::report::Report;
use super::surface::GroundSurface;
use super::watch::Watch;
use std::time::Instant;

/// The settings of the whole run.
#[derive(Clone, Debug)]
pub struct PipelineSettings {
    /// The settings of the noise search.
    pub noise: NoiseSettings,
    /// The settings of the cloth.
    pub csf: ClothSettings,
    /// The size of the cells of the neighbour index.
    pub index_cell: CellSize,
    /// The size of the cells of the ground surface.
    pub surface_cell: CellSize,
    /// The bands that sort the vegetation by height above ground.
    pub bands: HeightBands,
    /// The settings of the building search.
    pub buildings: BuildingSettings,
}

impl PipelineSettings {
    /// All the settings as lines for a report.
    pub fn describe(&self) -> Vec<(String, String)> {
        let mut lines = Vec::new();
        lines.push((
            "index cell".to_string(),
            format!("{:.3}", self.index_cell.get()),
        ));
        lines.push((
            "surface cell".to_string(),
            format!("{:.3}", self.surface_cell.get()),
        ));
        lines.extend(self.noise.describe());
        lines.extend(self.csf.describe());
        lines.extend(self.buildings.describe());
        for band in self.bands.bands() {
            lines.push((
                format!("band {} to {}", band.from, band.to),
                band.class.name().to_string(),
            ));
        }
        lines
    }
}

/// What the run produced.
#[derive(Clone, Debug)]
pub struct PipelineResult {
    /// The classified cloud.
    pub cloud: PointCloud,
    /// The ground surface made from the ground points.
    pub surface: GroundSurface,
    /// True for the points that are ground.
    pub ground: Vec<bool>,
    /// Every class change the run made.
    pub changes: Vec<Change>,
    /// The report.
    pub report: Report,
}

/// Run the whole chain on a cloud of points.
///
/// The steps are: find the noise, take it out of the cloth, let the cloth find
/// the ground, build the ground surface, give the noise its class, sort the
/// vegetation by height above ground and mark the buildings.
///
/// The cloth runs twice. The first run finds the ground and the surface, the
/// noise is then judged against that surface, and the second run finds the
/// ground again without the noise. A point that hangs below the ground would
/// otherwise hold the cloth down.
pub fn run(points: Vec<Point>, settings: &PipelineSettings) -> PipelineResult {
    // A watch that is never stopped always comes back with a result.
    run_watched(points, settings, &Watch::never())
        .expect("a run that nobody can stop always ends with a result")
}

/// [`run`], with progress and Cancel: None when the user stopped it.
pub fn run_watched(
    points: Vec<Point>,
    settings: &PipelineSettings,
    watch: &Watch,
) -> Option<PipelineResult> {
    let started = Instant::now();
    let mut cloud = PointCloud::new(points);
    let index = GridIndex::build(&cloud.points, settings.index_cell, cloud.origin);

    // The points that are worth looking at twice: they sit far from their
    // neighbours, they are alone, or they hang below the cloud.
    let means = noise::mean_neighbour_distance_watched(
        &cloud.points,
        &index,
        settings.noise.neighbours,
        settings.noise.radius,
        &watch.part(0.0, 0.15),
    )?;
    let outliers = noise::outliers_of(&means, settings.noise.sigma, settings.noise.rounds);
    drop(means);
    let isolated = noise::isolated_points_watched(
        &cloud.points,
        &index,
        settings.noise.radius,
        settings.noise.min_neighbours,
        &watch.part(0.15, 0.25),
    )?;
    let dropped = noise::low_outliers_watched(
        &cloud.points,
        &index,
        settings.noise.neighbours,
        settings.noise.radius,
        settings.noise.drop,
        &watch.part(0.25, 0.4),
    )?;
    let mut suspect: Vec<bool> = outliers
        .iter()
        .zip(&isolated)
        .zip(&dropped)
        .map(|((outlier, alone), low)| *outlier || *alone || *low)
        .collect();

    // Only the points that hang below the ground are kept out of the cloth.
    // The cloth rests on the lowest point of its neighbourhood, so a point
    // that floats above the cloud never holds the cloth down; only a point
    // below the ground does. The other suspects still get their noise class
    // later on.
    let below: Vec<bool> = dropped;

    // The first run of the cloth, on the points that are not below the ground.
    let (mut ground, mut cloth) =
        cloth_ground(&cloud.points, &settings.csf, &below, &watch.part(0.4, 0.65))?;
    let mut surface = surface_of(&cloud.points, &ground, settings.surface_cell, cloth.as_ref());

    // The noise is judged against the surface of the first run.
    let noise_changes = noise::classify_noise(
        &mut cloud.points,
        &surface,
        &suspect,
        &isolated,
        &settings.noise,
    );
    for change in &noise_changes {
        suspect[change.index] = true;
    }

    // The second run of the cloth, without the noise.
    (ground, cloth) = cloth_ground(&cloud.points, &settings.csf, &below, &watch.part(0.65, 0.9))?;
    surface = surface_of(&cloud.points, &ground, settings.surface_cell, cloth.as_ref());
    if watch.stopped() {
        return None;
    }

    let mut changes: Vec<Change> = Vec::new();
    for (index, point) in cloud.points.iter_mut().enumerate() {
        if ground[index] && point.class != Class::Ground {
            changes.push(Change {
                index,
                from: point.class,
                to: Class::Ground,
            });
            point.class = Class::Ground;
        }
    }
    changes.extend(noise_changes);
    changes.extend(height_above_ground::apply_bands(
        &mut cloud.points,
        &surface,
        &settings.bands,
    ));
    watch.at(0.92);
    changes.extend(buildings::detect_buildings(
        &mut cloud.points,
        &surface,
        &index,
        &settings.buildings,
    ));
    watch.at(1.0);

    let elapsed = started.elapsed();
    let mut report = Report::new(cloud.points.len(), settings.describe(), elapsed);
    report.counts = Report::count_classes(&cloud.points);

    Some(PipelineResult {
        cloud,
        surface,
        ground,
        changes,
        report,
    })
}

/// Run the cloth on the points that are not marked.
///
/// The cloth comes back with the result, because it bridges the holes in the
/// ground and the surface is filled with it.
fn cloth_ground(
    points: &[Point],
    settings: &ClothSettings,
    out: &[bool],
    watch: &Watch,
) -> Option<(Vec<bool>, Option<csf::Cloth>)> {
    let kept: Vec<Point> = points
        .iter()
        .enumerate()
        .filter(|(index, _)| !out[*index])
        .map(|(_, point)| *point)
        .collect();
    let result = csf::filter_ground_watched(&kept, settings, watch)?;
    let mut ground = vec![false; points.len()];
    let mut position = 0;
    for (index, is_out) in out.iter().enumerate() {
        if *is_out {
            continue;
        }
        ground[index] = result.ground[position];
        position += 1;
    }
    Some((ground, result.cloth))
}

/// The surface made from the ground points.
///
/// The cells without ground points are filled with the cloth, which bridges
/// the holes. The ground under a building is then at the level of the ground
/// beside it, and the roof of the building stands above it.
fn surface_of(
    points: &[Point],
    ground: &[bool],
    cell: CellSize,
    cloth: Option<&csf::Cloth>,
) -> GroundSurface {
    let ground_points: Vec<Point> = points
        .iter()
        .zip(ground)
        .filter(|(_, is_ground)| **is_ground)
        .map(|(point, _)| *point)
        .collect();
    let mut surface = GroundSurface::from_ground_points(&ground_points, cell);
    if let Some(cloth) = cloth {
        surface.fill_missing(|e, n| cloth.height_at(e, n));
    }
    surface
}
