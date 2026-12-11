//! A network to adjust, built from a job's raw observations
//! ([`Observations`]) with the job's reduced points ([`SurveyJob`]) as the
//! starting coordinates.
//!
//! Total station shots become directions (one set per backsight
//! orientation, the circle reading taken to face 1), slope distances (prism constant and
//! atmospheric ppm applied) and zenith angles (taken to face 1), with the
//! setup's instrument and target heights and the factor from a ground
//! distance to the grid (sea-level factor at the line's mean height, the
//! line scale factor by Simpson's rule, the setup's own scale), as
//! [`crate::reduce`] works them out. Where the controller averaged rounds
//! into a mean of turned angles, either the mean is adjusted (as TBC does)
//! or the shots themselves ([`Options::use_means`]).
//!
//! GNSS vectors become mark-to-mark vectors: the base antenna height is
//! taken off along the base's vertical, the rover's along its pole (tilted
//! by the pole's attitude when the receiver compensated tilt). Their
//! covariance is used as the controller stored it: on Trimble Access jobs
//! it is the precision the controller shows for the point (checked on
//! field files: horizontal and vertical precision equal √ of the
//! covariance rotated to east, north, up), whatever the record's error
//! scale.

use super::{Centring, Dimension, Hold, Kind, Network, NetworkPoint, Observation, Settings};
use crate::geodesy::{enu_axes, GRS80};
use crate::model::SurveyJob;
use crate::observations::{Measurement, Observations, TotalStationShot};
use crate::reduce::{grid_of, GridModel};
use std::collections::{HashMap, HashSet};

/// Standard errors used where the file has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Defaults {
    /// A horizontal direction (radians): 1".
    pub direction: f64,
    /// A zenith angle (radians): 1".
    pub zenith: f64,
    /// A distance: constant (m) plus parts per million.
    pub distance: f64,
    pub distance_ppm: f64,
    /// Centring of the instrument, the target, and the measured heights.
    pub centring: Centring,
    /// Use the instrument record's centring error, where it has one, in
    /// place of `centring.instrument`.
    pub file_centring: bool,
    /// Centring of a GNSS base and rover (horizontal and height).
    pub gnss_centring: Centring,
    /// A priori scalars (TBC's): each kind's whole error (its standard
    /// error, from the file or these defaults, and its centring) is
    /// multiplied by its scalar. 1 leaves them as they are.
    pub scalars: Scalars,
}

/// A priori scalars by kind of observation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scalars {
    pub direction: f64,
    pub zenith: f64,
    pub distance: f64,
    pub gnss: f64,
}

impl Default for Scalars {
    fn default() -> Self {
        Self {
            direction: 1.0,
            zenith: 1.0,
            distance: 1.0,
            gnss: 1.0,
        }
    }
}

impl Default for Defaults {
    fn default() -> Self {
        let second = (1.0_f64 / 3600.0).to_radians();
        Self {
            direction: second,
            zenith: second,
            distance: 0.002,
            distance_ppm: 2.0,
            centring: Centring {
                instrument: 0.001,
                target: 0.002,
                height: 0.002,
            },
            file_centring: true,
            gnss_centring: Centring {
                instrument: 0.002,
                target: 0.002,
                height: 0.003,
            },
            scalars: Scalars::default(),
        }
    }
}

/// How to build the network.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub dimension: Dimension,
    pub defaults: Defaults,
    /// Points held, by name: horizontal and vertical.
    pub held: Vec<(String, Hold, Hold)>,
    /// Azimuths held at their starting value, from one point to another:
    /// with one point held, a minimally constrained adjustment the way TBC
    /// does it.
    pub held_azimuths: Vec<(String, String)>,
    /// Adjust the controller's means of turned angles (rounds) in place of
    /// the shots they average, as TBC does; otherwise every shot, and a
    /// mean only where its shots are missing.
    pub use_means: bool,
}

/// Why a network could not be built.
#[derive(Debug, Clone, PartialEq)]
pub enum BuildError {
    /// The job's grid has a site calibration (or no projection), which
    /// this stage does not reproduce.
    NotAPlainGrid,
    /// No observation could be used.
    NoObservations,
    /// This file's grid is not the first file's: files joined into one
    /// network must share their coordinate system.
    DifferentGrids(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::NotAPlainGrid => write!(
                f,
                "the job's coordinate system has a site calibration or no projection"
            ),
            BuildError::NoObservations => write!(f, "the job has no usable observations"),
            BuildError::DifferentGrids(file) => write!(
                f,
                "{file} uses a different coordinate system from the first file"
            ),
        }
    }
}

impl std::error::Error for BuildError {}

/// A network and the settings to adjust it with, and what was left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    pub network: Network,
    pub settings: Settings,
    /// Observation records not used, with why.
    pub skipped: Vec<(String, &'static str)>,
}

/// Build the network of `obs`, starting from the points of `job`.
pub fn network(
    job: &SurveyJob,
    obs: &Observations,
    options: &Options,
) -> Result<Built, BuildError> {
    let model = GridModel::of(&obs.coordinate_system).ok_or(BuildError::NotAPlainGrid)?;
    let projection = match model {
        GridModel::Mercator(p) => Some(grid_of(&p)),
        GridModel::ScaleOnly(_) => None,
    };
    let d = &options.defaults;
    // Starting coordinates: the job's last reduced coordinates of a name.
    let separations: Vec<f64> = job
        .points
        .iter()
        .filter_map(|p| Some(p.geodetic?.height? - p.elevation?))
        .collect();
    let typical = if separations.is_empty() {
        0.0
    } else {
        separations.iter().sum::<f64>() / separations.len() as f64
    };
    let mut points: Vec<NetworkPoint> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for p in &job.points {
        let point = NetworkPoint {
            separation: p
                .geodetic
                .and_then(|g| Some(g.height? - p.elevation?))
                .unwrap_or(typical),
            ..NetworkPoint::new(&p.name, p.east, p.north, p.elevation.unwrap_or(0.0))
        };
        match index.get(&p.name) {
            Some(&i) => points[i] = point,
            None => {
                index.insert(p.name.clone(), points.len());
                points.push(point);
            }
        }
    }
    for (name, horizontal, vertical) in &options.held {
        if let Some(&i) = index.get(name) {
            points[i].horizontal = *horizontal;
            points[i].vertical = *vertical;
        }
    }

    // Which of a mean and its shots to use. A controller mean averages the
    // shots of its station to its point stored before it, so a shot with a
    // mean after it is averaged, and a mean with a shot before it has its
    // shots in the file. (A later shot, such as a backsight checked after
    // the rounds, stands on its own: TBC adjusts it too.)
    let shot_pair = |o: &crate::observations::Observation| match &o.measurement {
        Measurement::TotalStation(s) if !o.deleted => {
            Some((s.station_id.clone(), o.point.clone(), s.mean_of.is_some()))
        }
        _ => None,
    };
    let mut averaged: HashSet<&str> = HashSet::new();
    let mut later_mean: HashSet<(Option<String>, String)> = HashSet::new();
    for o in obs.observations.iter().rev() {
        if let Some((station, point, mean)) = shot_pair(o) {
            if mean {
                later_mean.insert((station, point));
            } else if later_mean.contains(&(station, point)) {
                averaged.insert(o.record_id.as_str());
            }
        }
    }
    let mut earlier_shot: HashSet<(Option<String>, String)> = HashSet::new();
    let mut mean_with_shots: HashSet<&str> = HashSet::new();
    for o in &obs.observations {
        if let Some((station, point, mean)) = shot_pair(o) {
            if !mean {
                earlier_shot.insert((station, point));
            } else if earlier_shot.contains(&(station, point)) {
                mean_with_shots.insert(o.record_id.as_str());
            }
        }
    }

    let mut out = Vec::new();
    let mut skipped = Vec::new();
    let mut curvature: Option<(bool, f64)> = None;
    for o in &obs.observations {
        let id = o.record_id.clone();
        if o.deleted {
            skipped.push((id, "deleted on the controller"));
            continue;
        }
        let Some(&target_point) = index.get(&o.point) else {
            skipped.push((id, "its point has no coordinates in the job"));
            continue;
        };
        match &o.measurement {
            Measurement::TotalStation(shot) => {
                if options.use_means && averaged.contains(o.record_id.as_str()) {
                    skipped.push((id, "a shot whose controller mean is used"));
                    continue;
                }
                if !options.use_means && mean_with_shots.contains(o.record_id.as_str()) {
                    skipped.push((id, "a controller mean of shots that are used themselves"));
                    continue;
                }
                let Some(setup) = shot.station_id.as_deref().and_then(|s| obs.stations.get(s))
                else {
                    skipped.push((id, "its station setup is missing"));
                    continue;
                };
                let Some(&station) = index.get(&setup.name) else {
                    skipped.push((id, "its station has no coordinates in the job"));
                    continue;
                };
                if setup.name == o.point {
                    skipped.push((id, "a shot to its own station"));
                    continue;
                }
                let instrument = setup
                    .instrument_id
                    .as_deref()
                    .and_then(|i| obs.instruments.get(i));
                let atmosphere = setup
                    .atmosphere_id
                    .as_deref()
                    .and_then(|a| obs.atmospheres.get(a));
                if curvature.is_none() {
                    curvature = atmosphere.map(|a| {
                        (
                            a.curvature_correction,
                            if a.refraction_correction {
                                a.refraction_coefficient
                            } else {
                                0.0
                            },
                        )
                    });
                }
                let target = shot.target_id.as_deref().and_then(|t| obs.targets.get(t));
                let (ht, prism) = target.map_or((0.0, 0.0), |t| (t.height, t.prism_constant));
                let hi = setup.instrument_height;
                let centring = Centring {
                    instrument: instrument
                        .and_then(|i| i.centring_error)
                        .filter(|_| d.file_centring)
                        .unwrap_or(d.centring.instrument),
                    ..d.centring
                };
                let factor = grid_factor(
                    &model,
                    &points[station],
                    &points[target_point],
                    setup.scale_factor,
                );
                let face2 = shot.vertical_circle > 180.0;
                // A controller mean's standard errors are the spread of
                // the few readings it averages, not a precision: it gets
                // the instrument's, over √ of how many it averages.
                let own = |e: Option<f64>| e.filter(|_| shot.mean_of.is_none());
                let averaged =
                    |k: usize| shot.mean_of.map_or(1.0, |n| f64::from(n[k].max(1)).sqrt());
                // The scalar multiplies the whole error, centring included
                // (as TBC does: checked against its reports' reference
                // factors by kind).
                let common = |kind: Kind, sd: f64, scalar: f64| Observation {
                    from: setup.name.clone(),
                    to: o.point.clone(),
                    kind,
                    sd: sd * scalar,
                    centring: Centring {
                        instrument: centring.instrument * scalar,
                        target: centring.target * scalar,
                        height: centring.height * scalar,
                    },
                    record: Some(o.record_id.clone()),
                    file: None,
                };
                if options.dimension != Dimension::Vertical {
                    let circle = direction_of(obs, shot, face2);
                    let sd = own(shot.horizontal_error)
                        .or(instrument.and_then(|i| i.horizontal_angle_precision))
                        .map_or(d.direction, f64::to_radians)
                        / averaged(0);
                    out.push(common(
                        Kind::Direction {
                            // One orientation unknown per backsight
                            // orientation (a setup re-oriented later starts
                            // a new set), as TBC does.
                            set: shot
                                .orientation_id
                                .clone()
                                .or(shot.station_id.clone())
                                .unwrap_or_default(),
                            value: circle.to_radians(),
                        },
                        sd,
                        d.scalars.direction,
                    ));
                }
                if let Some(raw) = shot.slope_distance {
                    let ppm = atmosphere.map_or(0.0, |a| a.ppm);
                    let slope = (raw + prism) * (1.0 + ppm * 1e-6);
                    let sd = own(shot.distance_error).unwrap_or_else(|| {
                        let (c, p) = instrument
                            .and_then(|i| Some((i.edm_precision?, i.edm_ppm.unwrap_or(0.0))))
                            .unwrap_or((d.distance, d.distance_ppm));
                        (c + p * 1e-6 * slope) / averaged(2)
                    });
                    out.push(common(
                        Kind::SlopeDistance {
                            value: slope,
                            instrument_height: hi,
                            target_height: ht,
                            grid_factor: factor,
                        },
                        sd,
                        d.scalars.distance,
                    ));
                }
                if options.dimension != Dimension::Horizontal {
                    let zenith = if face2 {
                        360.0 - shot.vertical_circle
                    } else {
                        shot.vertical_circle
                    };
                    let sd = own(shot.vertical_error)
                        .or(instrument.and_then(|i| i.vertical_angle_precision))
                        .map_or(d.zenith, f64::to_radians)
                        / averaged(1);
                    out.push(common(
                        Kind::Zenith {
                            value: zenith.to_radians(),
                            instrument_height: hi,
                            target_height: ht,
                            grid_factor: factor,
                        },
                        sd,
                        d.scalars.zenith,
                    ));
                }
            }
            Measurement::Gnss(v) => {
                let Some(cov) = v.covariance else {
                    skipped.push((id, "a GNSS vector without its covariance"));
                    continue;
                };
                let Some(tm) = projection else {
                    skipped.push((id, "a GNSS vector in a grid with no projection"));
                    continue;
                };
                let Some(&base) = index.get(&v.base) else {
                    skipped.push((id, "its base has no coordinates in the job"));
                    continue;
                };
                let at = |p: &NetworkPoint| {
                    let (lat, lon) = tm.inverse(p.east, p.north);
                    enu_axes(lat, lon)
                };
                let base_axes = at(&points[base]);
                let rover_axes = at(&points[target_point]);
                // The pole's direction in east, north, up, as in
                // `reduce::reduce_vector`.
                let pole = match v.tilt {
                    Some(t) => {
                        let (p, r, y) = (
                            t.pitch.to_radians(),
                            t.roll.to_radians(),
                            t.yaw.to_radians(),
                        );
                        let (x1, z1) = (r.sin(), r.cos());
                        let (x2, y2, z2) = (x1, -z1 * p.sin(), z1 * p.cos());
                        [x2 * y.cos() - y2 * y.sin(), x2 * y.sin() + y2 * y.cos(), z2]
                    }
                    None => [0.0, 0.0, 1.0],
                };
                let mut delta = v.delta;
                for (i, x) in delta.iter_mut().enumerate() {
                    let rover_up: f64 = (0..3).map(|k| pole[k] * rover_axes[k][i]).sum();
                    *x += v.base_antenna_height * base_axes[2][i] - v.antenna_height * rover_up;
                }
                let k = d.scalars.gnss;
                let s = k * k;
                out.push(Observation {
                    from: v.base.clone(),
                    to: o.point.clone(),
                    kind: Kind::Vector {
                        delta,
                        covariance: cov.map(|c| c * s),
                    },
                    sd: 0.0,
                    centring: Centring {
                        instrument: d.gnss_centring.instrument * k,
                        target: d.gnss_centring.target * k,
                        height: d.gnss_centring.height * k,
                    },
                    record: Some(o.record_id.clone()),
                    file: None,
                });
            }
        }
    }
    if out.is_empty() {
        return Err(BuildError::NoObservations);
    }
    out.extend(held_azimuths(&points, &options.held_azimuths));
    let (curve, refraction) = curvature.unwrap_or((true, 0.13));
    let radius = projection.map_or(GRS80.a, |tm| {
        let p = &points[0];
        GRS80.mean_radius(tm.inverse(p.east, p.north).0)
    });
    Ok(Built {
        network: Network {
            points,
            observations: out,
        },
        settings: Settings {
            dimension: options.dimension,
            projection,
            earth_radius: curve.then_some(radius),
            refraction,
            ..Settings::default()
        },
        skipped,
    })
}

/// The azimuths held at their starting value, from one point of `points`
/// to another (pairs naming a point it lacks are left out).
fn held_azimuths(points: &[NetworkPoint], held: &[(String, String)]) -> Vec<Observation> {
    let find = |name: &str| points.iter().find(|p| p.name == name);
    held.iter()
        .filter_map(|(from, to)| {
            let (a, b) = (find(from)?, find(to)?);
            Some(Observation {
                from: from.clone(),
                to: to.clone(),
                kind: Kind::Azimuth {
                    value: (b.east - a.east).atan2(b.north - a.north),
                },
                // TBC holds a "fixed" azimuth to 0.001".
                sd: (0.001_f64 / 3600.0).to_radians(),
                centring: Centring::default(),
                record: None,
                file: None,
            })
        })
        .collect()
}

/// One field file of a network joined from several: its name (for the
/// report), its reduced points and its raw observations.
#[derive(Debug, Clone, Copy)]
pub struct Part<'a> {
    pub file: &'a str,
    pub job: &'a SurveyJob,
    pub obs: &'a Observations,
}

/// How strongly a point's coordinates are trusted as a starting point:
/// the controller's Control class, then keyed in, then anything else.
fn rank(p: &crate::model::SurveyPoint) -> u8 {
    if p.classification
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case("Control"))
    {
        2
    } else if p.source == crate::model::PointSource::KeyedIn {
        1
    } else {
        0
    }
}

/// The points of several jobs as one job, joined by name (case as the
/// first file spells it): one point per name, in the order the names first
/// appear. Within a file its last record of a name wins, as in one job; a
/// later file replaces an earlier file's point only with a stronger one
/// (Control over keyed in over measured), so the control a day was
/// measured from is the control the joined network starts from.
pub fn join_jobs(jobs: &[&SurveyJob]) -> SurveyJob {
    let mut points: Vec<(usize, crate::model::SurveyPoint)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (k, job) in jobs.iter().enumerate() {
        for p in &job.points {
            match index.get(&p.name.to_lowercase()) {
                Some(&i) => {
                    let (file, old) = &points[i];
                    if *file == k || rank(p) > rank(old) {
                        let name = old.name.clone();
                        points[i] = (k, crate::model::SurveyPoint { name, ..p.clone() });
                    }
                }
                None => {
                    index.insert(p.name.to_lowercase(), points.len());
                    points.push((k, p.clone()));
                }
            }
        }
    }
    SurveyJob {
        name: None,
        points: points.into_iter().map(|(_, p)| p).collect(),
        deleted: jobs.iter().map(|j| j.deleted).sum(),
        skipped: jobs.iter().flat_map(|j| j.skipped.clone()).collect(),
    }
}

/// One network from several field files (a GNSS day and a total station
/// day, say), joined by point name. The starting coordinates are the
/// files' points joined by [`join_jobs`]; each file keeps its own setups,
/// orientations (a direction set is named after its file) and targets,
/// and each observation names its file. The files must share one grid.
pub fn networks(parts: &[Part], options: &Options) -> Result<Built, BuildError> {
    let Some(first) = parts.first() else {
        return Err(BuildError::NoObservations);
    };
    let grid = |o: &Observations| {
        (
            o.coordinate_system.projection,
            o.coordinate_system.scale_only,
        )
    };
    if let Some(other) = parts.iter().find(|p| grid(p.obs) != grid(first.obs)) {
        return Err(BuildError::DifferentGrids(other.file.to_string()));
    }
    // Names as the joined job spells them, so a file that writes `cp1`
    // joins the point the first file calls `CP1`.
    let jobs: Vec<&SurveyJob> = parts.iter().map(|p| p.job).collect();
    let joined = join_jobs(&jobs);
    let spelled: HashMap<String, String> = joined
        .points
        .iter()
        .map(|p| (p.name.to_lowercase(), p.name.clone()))
        .collect();
    let spell = |n: &str| {
        spelled
            .get(&n.to_lowercase())
            .cloned()
            .unwrap_or_else(|| n.to_string())
    };
    let each = Options {
        held_azimuths: Vec::new(),
        ..options.clone()
    };
    let mut joined_network: Option<Built> = None;
    for part in parts {
        let mut obs = part.obs.clone();
        for o in &mut obs.observations {
            o.point = spell(&o.point);
            if let Measurement::Gnss(v) = &mut o.measurement {
                v.base = spell(&v.base);
            }
        }
        for s in obs.stations.values_mut() {
            s.name = spell(&s.name);
        }
        let built = match network(&joined, &obs, &each) {
            Ok(b) => b,
            Err(BuildError::NoObservations) => continue,
            Err(e) => return Err(e),
        };
        let file = part.file.to_string();
        let observations = built.network.observations.into_iter().map(|mut o| {
            if let Kind::Direction { set, .. } = &mut o.kind {
                *set = format!("{file}: {set}");
            }
            o.file = Some(file.clone());
            o
        });
        let skipped = built
            .skipped
            .into_iter()
            .map(|(r, why)| (format!("{file}: {r}"), why));
        match &mut joined_network {
            None => {
                joined_network = Some(Built {
                    network: Network {
                        points: built.network.points,
                        observations: observations.collect(),
                    },
                    settings: built.settings,
                    skipped: skipped.collect(),
                })
            }
            Some(all) => {
                all.network.observations.extend(observations);
                all.skipped.extend(skipped);
            }
        }
    }
    let mut all = joined_network.ok_or(BuildError::NoObservations)?;
    let azimuths = held_azimuths(&all.network.points, &options.held_azimuths);
    all.network.observations.extend(azimuths);
    Ok(all)
}

/// The circle reading of `shot` in face 1 terms (degrees); for a
/// controller mean, the mean backsight reading plus the turned angle.
fn direction_of(obs: &Observations, shot: &TotalStationShot, face2: bool) -> f64 {
    if shot.mean_of.is_some() {
        let back = shot
            .orientation_id
            .as_deref()
            .and_then(|o| obs.orientations.get(o))
            .and_then(|o| o.mean_reading())
            .unwrap_or(0.0);
        (back + shot.horizontal_circle).rem_euclid(360.0)
    } else if face2 {
        (shot.horizontal_circle - 180.0).rem_euclid(360.0)
    } else {
        shot.horizontal_circle
    }
}

/// The factor from a ground horizontal distance between `a` and `b` to the
/// grid, at their starting coordinates.
fn grid_factor(model: &GridModel, a: &NetworkPoint, b: &NetworkPoint, setup_scale: f64) -> f64 {
    match model {
        GridModel::ScaleOnly(s) => s * setup_scale,
        GridModel::Mercator(p) => {
            let tm = grid_of(p);
            let scale_at = |e: f64, n: f64| {
                let (lat, lon) = tm.inverse(e, n);
                tm.forward(lat, lon).scale
            };
            let k = (scale_at(a.east, a.north)
                + 4.0 * scale_at((a.east + b.east) / 2.0, (a.north + b.north) / 2.0)
                + scale_at(b.east, b.north))
                / 6.0;
            let sea_level = if p.sea_level_correction {
                let (lat, _) = tm.inverse(a.east, a.north);
                let r = GRS80.mean_radius(lat);
                let h = (a.elevation + a.separation + b.elevation + b.separation) / 2.0;
                r / (r + h)
            } else {
                1.0
            };
            k * sea_level * setup_scale
        }
    }
}
