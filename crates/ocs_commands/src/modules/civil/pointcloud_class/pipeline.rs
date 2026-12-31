//! The usual order of work, from a raw cloud to a classified cloud.

use super::buildings::{self, BuildingSettings};
use super::csf::{self, ClothSettings};
use super::height_above_ground::{self, HeightBands};
use super::noise::{self, NoiseSettings};
use super::params::CellSize;
use super::points::{Change, Class, Point, PointCloud};
use super::raised::{self, Patch, Raised};
use super::report::Report;
use super::surface::GroundSurface;
use super::tree::Tree;
use super::watch::Watch;
use std::time::Instant;

/// The settings of the whole run.
#[derive(Clone, Debug)]
pub struct PipelineSettings {
    /// The settings of the noise search.
    pub noise: NoiseSettings,
    /// The settings of the cloth.
    pub csf: ClothSettings,
    /// The size of the cells that say which of two neighbours at the same
    /// distance comes first.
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
/// The points that hang below the cloud are found first and kept out of the
/// cloth, because they would hold it down.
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
    let tree = Tree::build(&cloud.points, cloud.origin, settings.index_cell.get());
    watch.at(0.05);

    // The points that are worth looking at twice: they sit far from their
    // neighbours, they are alone, or they hang below the cloud.
    let around = noise::look_around(&tree, cloud.points.len(), &settings.noise, &watch.part(0.05, 0.25))?;
    let outliers = noise::outliers_of(&around.means, settings.noise.sigma, settings.noise.rounds);
    let noise::Neighbourhood { means, alone, low: below } = around;
    drop(means);
    let suspect: Vec<bool> = outliers
        .iter()
        .zip(&alone)
        .zip(&below)
        .map(|((outlier, alone), low)| *outlier || *alone || *low)
        .collect();

    // Only the points that hang below the ground are kept out of the cloth.
    // The cloth rests on the lowest point of its neighbourhood, so a point
    // that floats above the cloud never holds the cloth down; only a point
    // below the ground does. The other suspects still get their noise class
    // later on.
    let csf::ClothResult { ground, cloth, raised } =
        csf::filter_ground_watched(&cloud.points, &tree, &below, &settings.csf, &watch.part(0.25, 0.75))?;
    let surface = surface_of(&cloud.points, &ground, settings.surface_cell, cloth.as_ref());
    drop(cloth);

    // The noise is judged against the ground found.
    let noise_changes = noise::classify_noise(
        &mut cloud.points,
        &surface,
        &suspect,
        &alone,
        &settings.noise,
    );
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
    changes.extend(buildings::detect_buildings(
        &mut cloud.points,
        &tree,
        &surface,
        &settings.buildings,
        &watch.part(0.77, 1.0),
    )?);
    watch.at(1.0);

    let elapsed = started.elapsed();
    let mut report = Report::new(cloud.points.len(), settings.describe(), elapsed);
    report.counts = Report::count_classes(&cloud.points);
    report.raised = worth_naming(&cloud.points, &tree, raised, &settings.buildings);

    Some(PipelineResult {
        cloud,
        surface,
        ground,
        changes,
        report,
    })
}

/// The patches on steep sides that are large enough for a building, the
/// largest first: those that stayed ground, and of those left out the ones
/// with the points of a building in them. A tree is not named. Points of the
/// walls say nothing, as most of them are no building and there can be more
/// of them than of the roof.
fn worth_naming(points: &[Point], tree: &Tree, raised: Raised, settings: &BuildingSettings) -> Vec<Patch> {
    let mut building = vec![0; raised.patches.len()];
    for (spot, patch) in tree.spots.iter().zip(&raised.patch).filter(|(_, patch)| **patch != raised::NONE) {
        building[*patch as usize] += usize::from(points[spot.i as usize].class == Class::Building);
    }
    let mut patches: Vec<Patch> = raised
        .patches
        .into_iter()
        .zip(building)
        .filter(|(patch, building)| {
            patch.size[0].hypot(patch.size[1]) >= settings.min_size.get() && (!patch.out || *building >= settings.min_points.get())
        })
        .map(|(patch, _)| patch)
        .collect();
    patches.sort_by(|a, b| (b.size[0] * b.size[1]).total_cmp(&(a.size[0] * a.size[1])));
    patches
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
