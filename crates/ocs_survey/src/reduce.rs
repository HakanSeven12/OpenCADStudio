//! Reduction of single observations to grid coordinates, the way the
//! controller does it, and a check of every observation of a job against
//! the controller's own coordinates.
//!
//! Total station: slope distance plus prism constant, scaled by the
//! atmospheric ppm; horizontal and vertical components from the zenith
//! angle; curvature and refraction; instrument and target heights; the
//! horizontal distance reduced to the ellipsoid (sea-level factor) and to
//! the grid (line scale factor, Simpson's rule) and by the setup's scale;
//! the grid azimuth is the circle reading plus the orientation correction.
//!
//! GNSS: the vector is added to the base's antenna phase centre (the base
//! keyed in as latitude, longitude and ellipsoidal height); the rover's
//! antenna height is taken off along the pole, tilted by the pole's
//! attitude when the receiver compensated tilt (yaw about up, then pitch,
//! then roll); the ground point is projected to the grid. Its elevation
//! needs a geoid model (a later stage), so it is checked as an ellipsoidal
//! height.

use crate::geodesy::{enu_axes, TransverseMercator, GRS80};
use crate::model::SurveyJob;
use crate::observations::{
    GnssVector, Grid, Measurement, Observations, Projection, TotalStationShot,
};
use std::collections::HashMap;

/// A known point a reduction starts from: grid coordinates and the
/// geoid separation there (ellipsoidal height minus elevation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Known {
    pub east: f64,
    pub north: f64,
    pub elevation: Option<f64>,
    pub separation: f64,
}

/// How the job's grid relates to the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridModel {
    /// A Transverse Mercator projection (MGA2020 ...).
    Mercator(Projection),
    /// A plain local grid: horizontal distances times this scale.
    ScaleOnly(f64),
}

impl GridModel {
    /// The grid model of a coordinate system with no site calibration.
    pub fn of(cs: &crate::observations::CoordinateSystem) -> Option<Self> {
        if !cs.is_plain_grid() {
            return None;
        }
        cs.projection
            .map(Self::Mercator)
            .or(cs.scale_only.map(Self::ScaleOnly))
    }
}

/// The grid of a projection record.
pub fn grid_of(p: &Projection) -> TransverseMercator {
    TransverseMercator {
        ellipsoid: GRS80,
        central_meridian: p.central_meridian,
        origin_latitude: p.origin_latitude,
        scale: p.scale,
        false_easting: p.false_easting,
        false_northing: p.false_northing,
    }
}

/// The grid coordinates of total station shot `shot` from its station at
/// `station`. `None` when the shot has no distance or its setup records
/// are missing.
pub fn reduce_shot(
    obs: &Observations,
    shot: &TotalStationShot,
    station: Known,
    model: &GridModel,
) -> Option<Grid> {
    reduce_shot_with(obs, shot, station, model, None)
}

/// [`reduce_shot`] with the target height `target_height` in place of the
/// shot's own.
fn reduce_shot_with(
    obs: &Observations,
    shot: &TotalStationShot,
    station: Known,
    model: &GridModel,
    height_override: Option<f64>,
) -> Option<Grid> {
    let setup = obs.stations.get(shot.station_id.as_deref()?)?;
    let orientation = obs.orientations.get(shot.orientation_id.as_deref()?)?;
    let (target_height, prism_constant) = shot
        .target_id
        .as_deref()
        .and_then(|t| obs.targets.get(t))
        .map_or((0.0, 0.0), |t| (t.height, t.prism_constant));
    let target_height = height_override.unwrap_or(target_height);
    let atmosphere = setup
        .atmosphere_id
        .as_deref()
        .and_then(|a| obs.atmospheres.get(a));
    let ppm = atmosphere.map_or(0.0, |a| a.ppm);
    let slope = (shot.slope_distance? + prism_constant) * (1.0 + ppm * 1e-6);
    // A face 2 shot reads its zenith angle past 180° and its circle half a
    // turn round.
    let face2 = shot.vertical_circle > 180.0;
    let zenith = shot.vertical_circle.to_radians();
    let level = slope * zenith.sin().abs();
    let mut rise = slope * zenith.cos();
    let mercator = match model {
        GridModel::Mercator(p) => {
            let grid = grid_of(p);
            let (lat, lon) = grid.inverse(station.east, station.north);
            Some((p, grid, lat, lon))
        }
        GridModel::ScaleOnly(_) => None,
    };
    // A local grid has no latitude: the earth's curvature then uses the
    // ellipsoid's equatorial radius (the difference is far below 0.01 mm
    // at survey distances).
    let radius = mercator.map_or(GRS80.a, |(_, _, lat, _)| GRS80.mean_radius(lat));
    if let Some(a) = atmosphere.filter(|a| a.curvature_correction) {
        let k = if a.refraction_correction {
            a.refraction_coefficient
        } else {
            0.0
        };
        rise += (1.0 - k) * level * level / (2.0 * radius);
    }
    let elevation = station
        .elevation
        .map(|z| z + setup.instrument_height + rise - target_height);
    // The horizontal distance at the mean ellipsoidal height of the line,
    // reduced to the ellipsoid, then to the grid.
    let sea_level = mercator.is_some_and(|(p, ..)| p.sea_level_correction);
    let ellipsoidal = match (station.elevation, sea_level) {
        (Some(z), true) => {
            let h = z + station.separation + (setup.instrument_height + rise - target_height) / 2.0;
            level * radius / (radius + h)
        }
        _ => level,
    };
    // A controller mean holds the angle turned from the backsight.
    let azimuth = if shot.mean_of.is_some() {
        orientation.azimuth_of_turned(shot.horizontal_circle)
    } else {
        orientation.azimuth(shot.horizontal_circle, face2)
    }
    .to_radians();
    let Some((_, grid, lat, lon)) = mercator else {
        let GridModel::ScaleOnly(scale) = model else {
            unreachable!()
        };
        let d = ellipsoidal * scale * setup.scale_factor;
        return Some(Grid {
            east: station.east + d * azimuth.sin(),
            north: station.north + d * azimuth.cos(),
            elevation,
        });
    };
    let k1 = grid.forward(lat, lon).scale;
    let at = |d: f64| {
        (
            station.east + d * azimuth.sin(),
            station.north + d * azimuth.cos(),
        )
    };
    let scale_at = |(e, n): (f64, f64)| {
        let (la, lo) = grid.inverse(e, n);
        grid.forward(la, lo).scale
    };
    // Line scale factor by Simpson's rule, from a first guess of the end.
    let first = ellipsoidal * k1 * setup.scale_factor;
    let k_line = (k1 + 4.0 * scale_at(at(first / 2.0)) + scale_at(at(first))) / 6.0;
    let (east, north) = at(ellipsoidal * k_line * setup.scale_factor);
    Some(Grid {
        east,
        north,
        elevation,
    })
}

/// A GNSS observation reduced: grid position and ellipsoidal height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GnssReduced {
    pub east: f64,
    pub north: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub ellipsoidal_height: f64,
}

/// The ground point of GNSS vector `v` observed in record `record_id`.
/// `None` when its base was not keyed in with an ellipsoidal height.
pub fn reduce_vector(
    obs: &Observations,
    v: &GnssVector,
    record_id: &str,
    projection: &Projection,
) -> Option<GnssReduced> {
    let base = obs.base(&v.base, record_id)?;
    let b = GRS80.to_ecef(
        base.latitude,
        base.longitude,
        base.height? + v.base_antenna_height,
    );
    let antenna = [b[0] + v.delta[0], b[1] + v.delta[1], b[2] + v.delta[2]];
    let (lat, lon, _) = GRS80.from_ecef(antenna);
    // The pole's direction (antenna above the mark) in east, north, up.
    let up = match v.tilt {
        Some(t) => {
            let (p, r, y) = (
                t.pitch.to_radians(),
                t.roll.to_radians(),
                t.yaw.to_radians(),
            );
            // Rz(yaw) · Rx(pitch) · Ry(roll) · (0, 0, 1)
            let (x1, y1, z1) = (r.sin(), 0.0, r.cos());
            let (x2, y2, z2) = (x1, y1 * p.cos() - z1 * p.sin(), y1 * p.sin() + z1 * p.cos());
            [x2 * y.cos() - y2 * y.sin(), x2 * y.sin() + y2 * y.cos(), z2]
        }
        None => [0.0, 0.0, 1.0],
    };
    let axes = enu_axes(lat, lon);
    let mark: Vec<f64> = (0..3)
        .map(|i| {
            antenna[i]
                - v.antenna_height * (up[0] * axes[0][i] + up[1] * axes[1][i] + up[2] * axes[2][i])
        })
        .collect();
    let (latitude, longitude, ellipsoidal_height) = GRS80.from_ecef([mark[0], mark[1], mark[2]]);
    let g = grid_of(projection).forward(latitude, longitude);
    Some(GnssReduced {
        east: g.east,
        north: g.north,
        latitude,
        longitude,
        ellipsoidal_height,
    })
}

/// How one recomputed observation differs from the controller's
/// coordinates (recomputed minus controller), in metres.
#[derive(Debug, Clone, PartialEq)]
pub struct Residual {
    pub record_id: String,
    pub point: String,
    pub gnss: bool,
    pub d_east: f64,
    pub d_north: f64,
    /// Elevation difference (total station) or ellipsoidal height
    /// difference against the point's reduction (GNSS, when this record is
    /// the one the point was reduced from).
    pub d_up: Option<f64>,
}

impl Residual {
    pub fn horizontal(&self) -> f64 {
        self.d_east.hypot(self.d_north)
    }
}

/// The check of a job's observations against the controller.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Check {
    pub residuals: Vec<Residual>,
    /// Observations not recomputed, with why.
    pub not_checked: Vec<(String, &'static str)>,
}

impl Check {
    /// The largest horizontal and vertical residuals.
    pub fn worst(&self) -> (f64, f64) {
        self.residuals.iter().fold((0.0_f64, 0.0_f64), |(h, v), r| {
            (h.max(r.horizontal()), v.max(r.d_up.map_or(0.0, f64::abs)))
        })
    }
}

/// Every observation of `obs` recomputed from its raw values and compared
/// with the coordinates the controller stored for it. Stations come from
/// the job's reduced points (`job`).
/// The setup point of a shot as known in the job: its reduced position and
/// the geoid separation there (`typical` when the point has no
/// ellipsoidal height).
fn station_of(
    job: &SurveyJob,
    obs: &Observations,
    shot: &TotalStationShot,
    typical: f64,
) -> Option<Known> {
    let name = &obs.stations.get(shot.station_id.as_deref()?)?.name;
    let station = job.points.iter().find(|p| &p.name == name)?;
    Some(Known {
        east: station.east,
        north: station.north,
        elevation: station.elevation,
        separation: station
            .geodetic
            .and_then(|g| Some(g.height? - station.elevation?))
            .unwrap_or(typical),
    })
}

/// The mean geoid separation of the job's points that have both an
/// elevation and an ellipsoidal height (0 when none has).
fn typical_separation(job: &SurveyJob) -> f64 {
    let separations: Vec<f64> = job
        .points
        .iter()
        .filter_map(|p| Some(p.geodetic?.height? - p.elevation?))
        .collect();
    if separations.is_empty() {
        0.0
    } else {
        separations.iter().sum::<f64>() / separations.len() as f64
    }
}

/// The coordinates total station record `record_id` gets with the target
/// height `height`: the controller's own coordinates moved by the change
/// the new height makes. Where the job's grid cannot be recomputed (a site
/// calibration) the elevation alone moves, by the change of height.
pub fn with_target_height(
    job: &SurveyJob,
    obs: &Observations,
    record_id: &str,
    height: f64,
) -> Option<Grid> {
    let o = obs.observations.iter().find(|o| o.record_id == record_id)?;
    let Measurement::TotalStation(shot) = &o.measurement else {
        return None;
    };
    let computed = o.computed?;
    let old = shot
        .target_id
        .as_deref()
        .and_then(|t| obs.targets.get(t))
        .map_or(0.0, |t| t.height);
    let moved = GridModel::of(&obs.coordinate_system).and_then(|model| {
        let station = station_of(job, obs, shot, typical_separation(job))?;
        let before = reduce_shot_with(obs, shot, station, &model, Some(old))?;
        let after = reduce_shot_with(obs, shot, station, &model, Some(height))?;
        Some(Grid {
            east: computed.east + after.east - before.east,
            north: computed.north + after.north - before.north,
            elevation: computed
                .elevation
                .zip(after.elevation.zip(before.elevation))
                .map(|(z, (a, b))| z + a - b),
        })
    });
    Some(moved.unwrap_or(Grid {
        elevation: computed.elevation.map(|z| z + old - height),
        ..computed
    }))
}

pub fn check(job: &SurveyJob, obs: &Observations) -> Check {
    let mut out = Check::default();
    let cs = &obs.coordinate_system;
    let Some(model) = GridModel::of(cs) else {
        for o in &obs.observations {
            out.not_checked.push((
                o.record_id.clone(),
                "the job's coordinate system has a site calibration or no projection",
            ));
        }
        return out;
    };
    let points: HashMap<&str, &crate::model::SurveyPoint> =
        job.points.iter().map(|p| (p.name.as_str(), p)).collect();
    // The separation for stations without an ellipsoidal height.
    let typical = typical_separation(job);
    for o in &obs.observations {
        let Some(computed) = o.computed else {
            out.not_checked
                .push((o.record_id.clone(), "the controller stored no coordinates"));
            continue;
        };
        match &o.measurement {
            Measurement::TotalStation(shot) => {
                let Some(known) = station_of(job, obs, shot, typical) else {
                    out.not_checked
                        .push((o.record_id.clone(), "its station is not a reduced point"));
                    continue;
                };
                match reduce_shot(obs, shot, known, &model) {
                    Some(g) => out.residuals.push(Residual {
                        record_id: o.record_id.clone(),
                        point: o.point.clone(),
                        gnss: false,
                        d_east: g.east - computed.east,
                        d_north: g.north - computed.north,
                        d_up: g.elevation.zip(computed.elevation).map(|(a, b)| a - b),
                    }),
                    None => out
                        .not_checked
                        .push((o.record_id.clone(), "a distance or setup record is missing")),
                }
            }
            Measurement::Gnss(_) if !matches!(model, GridModel::Mercator(_)) => {
                out.not_checked.push((
                    o.record_id.clone(),
                    "a GNSS vector in a grid with no projection",
                ));
            }
            Measurement::Gnss(v) => match reduce_vector(
                obs,
                v,
                &o.record_id,
                cs.projection.as_ref().expect("a Mercator grid"),
            ) {
                Some(g) => {
                    let reduced = points
                        .get(o.point.as_str())
                        .filter(|p| p.record_id.as_deref() == Some(o.record_id.as_str()));
                    out.residuals.push(Residual {
                        record_id: o.record_id.clone(),
                        point: o.point.clone(),
                        gnss: true,
                        d_east: g.east - computed.east,
                        d_north: g.north - computed.north,
                        d_up: reduced
                            .and_then(|p| p.geodetic?.height)
                            .map(|h| g.ellipsoidal_height - h),
                    });
                }
                None => out.not_checked.push((
                    o.record_id.clone(),
                    "its base has no keyed-in geodetic position",
                )),
            },
        }
    }
    out
}
