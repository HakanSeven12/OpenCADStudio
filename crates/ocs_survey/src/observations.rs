//! The raw observations of a job: what the instruments measured, before
//! any reduction, with the setups they need (stations, targets,
//! atmosphere, antennas) and the job's coordinate system.
//!
//! Units are the file's: metres, degrees (decimal), parts per million.
//! Records keep their file ids so observations can find their setups.

use std::collections::HashMap;

/// The grid coordinates the controller computed for an observation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub east: f64,
    pub north: f64,
    pub elevation: Option<f64>,
}

/// A geodetic position (degrees, metres above the ellipsoid).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geodetic {
    pub latitude: f64,
    pub longitude: f64,
    pub height: Option<f64>,
}

/// Atmospheric settings of a total station setup.
#[derive(Debug, Clone, PartialEq)]
pub struct Atmosphere {
    /// The distance correction in parts per million.
    pub ppm: f64,
    pub pressure: Option<f64>,
    pub temperature: Option<f64>,
    pub curvature_correction: bool,
    pub refraction_correction: bool,
    pub refraction_coefficient: f64,
}

/// The instrument of a setup and the precisions it was used with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Instrument {
    pub model: Option<String>,
    pub serial: Option<String>,
    /// Standard errors of an angle (degrees) and of a distance (metres
    /// plus parts per million).
    pub horizontal_angle_precision: Option<f64>,
    pub vertical_angle_precision: Option<f64>,
    pub edm_precision: Option<f64>,
    pub edm_ppm: Option<f64>,
    pub centring_error: Option<f64>,
}

/// A total station setup.
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub name: String,
    /// The reduced instrument height (to the trunnion axis).
    pub instrument_height: f64,
    /// The height as measured, when the file has it.
    pub measured_height: Option<f64>,
    /// The setup's own scale factor (1 unless a scale was set or resected).
    pub scale_factor: f64,
    pub instrument_id: Option<String>,
    pub atmosphere_id: Option<String>,
    /// `StationSetup`, `Resection`, `StationSetupPlus` ...
    pub kind: Option<String>,
}

/// The orientation of a setup from its backsight: azimuth = horizontal
/// circle + `correction` (degrees), for the mean of the backsight's faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Orientation {
    pub station_record: Option<String>,
    pub station: String,
    pub backsight: Option<String>,
    pub correction: f64,
    /// The backsight's circle readings on each face: a shot is turned from
    /// the reading on its own face.
    pub face1_reading: Option<f64>,
    pub face2_reading: Option<f64>,
}

impl Orientation {
    /// The backsight's circle reading, the mean of its faces in face 1
    /// terms.
    pub fn mean_reading(&self) -> Option<f64> {
        let wrap = |a: f64| (a + 180.0).rem_euclid(360.0) - 180.0;
        match (self.face1_reading, self.face2_reading) {
            (Some(a), Some(b)) => Some(a + wrap(b - 180.0 - a) / 2.0),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b - 180.0),
            (None, None) => None,
        }
    }

    /// The grid azimuth (degrees) of an angle turned clockwise from the
    /// backsight (a controller mean of turned angles).
    pub fn azimuth_of_turned(&self, turned: f64) -> f64 {
        (self.mean_reading().unwrap_or(0.0) + turned + self.correction).rem_euclid(360.0)
    }

    /// The grid azimuth (degrees) of a horizontal circle reading taken on
    /// face 2 when `face2`.
    pub fn azimuth(&self, circle: f64, face2: bool) -> f64 {
        let wrap = |a: f64| (a + 180.0).rem_euclid(360.0) - 180.0;
        let (f1, f2) = (self.face1_reading, self.face2_reading);
        // The mean reading in face 1 terms, and this face's own reading.
        let mean = match (f1, f2) {
            (Some(a), Some(b)) => Some(a + wrap(b - 180.0 - a) / 2.0),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b - 180.0),
            (None, None) => None,
        };
        let own = if face2 { f2.map(|b| b - 180.0) } else { f1 };
        let face_shift = mean.zip(own).map_or(0.0, |(m, o)| wrap(m - o));
        let reading = if face2 { circle - 180.0 } else { circle };
        (reading + self.correction + face_shift).rem_euclid(360.0)
    }
}

/// A prism or target.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub height: f64,
    pub measured_height: Option<f64>,
    /// Added to the measured slope distance (often negative).
    pub prism_constant: f64,
    pub prism_type: Option<String>,
}

/// A total station shot: circle readings and the slope distance.
#[derive(Debug, Clone, PartialEq)]
pub struct TotalStationShot {
    pub horizontal_circle: f64,
    /// The zenith angle (90° is level).
    pub vertical_circle: f64,
    pub slope_distance: Option<f64>,
    /// `Face1` or `Face2`.
    pub face: Option<String>,
    /// Standard errors: degrees, degrees, metres.
    pub horizontal_error: Option<f64>,
    pub vertical_error: Option<f64>,
    pub distance_error: Option<f64>,
    pub station_id: Option<String>,
    pub orientation_id: Option<String>,
    pub target_id: Option<String>,
    /// A mean of several readings made by the controller (a `MeanTurnedAngle`
    /// record): how many horizontal angles, vertical angles and distances
    /// it averages. The circle readings are then in face 1 terms.
    pub mean_of: Option<[u32; 3]>,
}

/// The attitude of a tilt-compensated GNSS pole (degrees).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attitude {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
}

/// Quality figures the receiver stored with a GNSS point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GnssQuality {
    pub satellites: Option<u32>,
    pub pdop: Option<f64>,
    pub hdop: Option<f64>,
    pub vdop: Option<f64>,
    pub horizontal_sd: Option<f64>,
    pub vertical_sd: Option<f64>,
}

/// A GNSS vector from a base to the rover's antenna.
#[derive(Debug, Clone, PartialEq)]
pub struct GnssVector {
    /// The base point's name.
    pub base: String,
    /// The base antenna height (to its phase centre).
    pub base_antenna_height: f64,
    /// ECEF differences base → rover antenna.
    pub delta: [f64; 3],
    /// The vector's covariance (xx, xy, xz, yy, yz, zz), in m², and the
    /// receiver's error scale for it.
    pub covariance: Option<[f64; 6]>,
    pub error_scale: Option<f64>,
    /// The rover antenna height to its phase centre, and as measured.
    pub antenna_height: f64,
    pub measured_antenna_height: Option<f64>,
    /// The pole's attitude when the receiver compensated tilt.
    pub tilt: Option<Attitude>,
    pub quality: GnssQuality,
}

/// What an observation measured.
#[derive(Debug, Clone, PartialEq)]
pub enum Measurement {
    TotalStation(TotalStationShot),
    Gnss(GnssVector),
}

/// One stored observation of a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub record_id: String,
    pub point: String,
    pub code: String,
    pub classification: Option<String>,
    pub method: Option<String>,
    pub deleted: bool,
    pub measurement: Measurement,
    /// The controller's own coordinates for this observation.
    pub computed: Option<Grid>,
}

/// The job's map projection: Transverse Mercator parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    pub central_meridian: f64,
    pub origin_latitude: f64,
    pub scale: f64,
    pub false_easting: f64,
    pub false_northing: f64,
    /// Ground distances are reduced to the ellipsoid before the grid scale.
    pub sea_level_correction: bool,
}

/// The job's coordinate system, as the controller recorded it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoordinateSystem {
    pub system: Option<String>,
    pub zone: Option<String>,
    pub datum: Option<String>,
    /// A Transverse Mercator projection, when the job has one.
    pub projection: Option<Projection>,
    /// A plain local grid with no projection, only a scale (`ScaleOnly`,
    /// usually 1): distances are scaled, nothing else.
    pub scale_only: Option<f64>,
    /// `Grid`, `KeyedInGroundScaleFactor` ...
    pub local_site: Option<String>,
    /// `NoAdjustment`, `PlaneAdjustment` (a site calibration).
    pub horizontal_adjustment: Option<String>,
    /// `GeoidModel`, `InclinedPlane`, `GeoidModelAndInclinedPlane` ...
    pub vertical_adjustment: Option<String>,
    pub geoid: Option<String>,
}

impl CoordinateSystem {
    /// True for a plain grid: a Transverse Mercator projection or a scale
    /// only, with no site calibration on top.
    pub fn is_plain_grid(&self) -> bool {
        (self.projection.is_some() || self.scale_only.is_some())
            && self.local_site.as_deref().is_none_or(|s| s == "Grid")
            && self
                .horizontal_adjustment
                .as_deref()
                .is_none_or(|s| s == "NoAdjustment")
    }
}

/// Everything measured in a job, in the order it was stored.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Observations {
    pub coordinate_system: CoordinateSystem,
    pub stations: HashMap<String, Station>,
    pub orientations: HashMap<String, Orientation>,
    pub targets: HashMap<String, Target>,
    pub atmospheres: HashMap<String, Atmosphere>,
    pub instruments: HashMap<String, Instrument>,
    /// Points keyed in with geodetic coordinates (GNSS bases), by record id,
    /// in file order.
    pub geodetic_points: Vec<(String, String, Geodetic)>,
    pub observations: Vec<Observation>,
}

impl Observations {
    /// The geodetic position of base `name` as last keyed in before record
    /// `before` (a base can be re-keyed during a job).
    pub fn base(&self, name: &str, before: &str) -> Option<Geodetic> {
        let order = |id: &str| u64::from_str_radix(id, 16).ok();
        let limit = order(before);
        self.geodetic_points
            .iter()
            .filter(|(id, n, _)| n == name && limit.is_none_or(|l| order(id).is_none_or(|o| o < l)))
            .map(|(_, _, g)| *g)
            .next_back()
    }
}
