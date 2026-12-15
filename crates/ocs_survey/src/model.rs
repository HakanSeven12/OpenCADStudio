//! The survey model: what a controller file says about the points it
//! measured. Only the parts needed so far; observations come later.

/// How a point was obtained in the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointSource {
    /// Measured with a GNSS receiver (RTK, static, fast static).
    Gnss,
    /// Measured with a total station (a direct reading, a mean of turned
    /// angles, a resected station).
    TotalStation,
    /// Typed in on the controller.
    KeyedIn,
    /// Copied from another point or job.
    Copied,
    /// Anything else (averaged, computed, unknown method).
    Other,
}

impl PointSource {
    /// A short English name, for reports.
    pub fn label(self) -> &'static str {
        match self {
            PointSource::Gnss => "GNSS",
            PointSource::TotalStation => "total station",
            PointSource::KeyedIn => "keyed in",
            PointSource::Copied => "copied",
            PointSource::Other => "other",
        }
    }
}

/// The precision the controller reported for a measured point, in the
/// job's distance unit (metres for a metric job). A value the file does
/// not have is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Precision {
    pub horizontal: Option<f64>,
    pub vertical: Option<f64>,
}

/// One attribute of a feature code: its name and value as the file has
/// them (the value is text: a number, a list item, a date ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub value: String,
}

/// A feature code with its attributes, as picked from the controller's
/// feature library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feature {
    pub code: String,
    pub attributes: Vec<Attribute>,
}

/// One reduced point: the coordinates the controller settled on for a
/// point name, with what is known about how it was measured.
#[derive(Debug, Clone, PartialEq)]
pub struct SurveyPoint {
    /// The point name (Trimble names are text: `1001`, `CP1`, `STN2a`).
    pub name: String,
    /// The id of the field book record the point comes from, when known.
    pub record_id: Option<String>,
    /// Grid easting, northing and elevation. The elevation is `None` for a
    /// 2D point.
    pub east: f64,
    pub north: f64,
    pub elevation: Option<f64>,
    /// The code as typed in the field, control words included
    /// (`TK01 B`), so it can be processed into linework.
    pub code: String,
    /// The two free-text descriptions, when the job uses them.
    pub description1: Option<String>,
    pub description2: Option<String>,
    /// Feature codes with their attributes. None means neither the reduction
    /// nor its field book record supplies Features; Some(empty) is explicit.
    pub features: Option<Vec<Feature>>,
    pub source: PointSource,
    /// The controller's measuring method as written in the file
    /// (`GpsRTKQuickMark`, `DirectReading`, `Coordinates` ...).
    pub method: Option<String>,
    /// The controller's classification (`Normal`, `Control`, `Check`,
    /// `Stakeout`, `BackSight`, `MTA` ...).
    pub classification: Option<String>,
    /// The precision of a measured point, when the file has it.
    pub precision: Option<Precision>,
    /// When the point was stored, as written in the file.
    pub time_stamp: Option<String>,
    /// Its geodetic position (GDA2020 or the job's global datum), when the
    /// file has it: with the grid elevation it gives the geoid separation.
    pub geodetic: Option<crate::observations::Geodetic>,
}

/// The reduced points of one controller job, in measurement order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurveyJob {
    /// The job name, when the file has it.
    pub name: Option<String>,
    pub points: Vec<SurveyPoint>,
    /// Point records the surveyor deleted on the controller: left out of
    /// `points`, counted for the report.
    pub deleted: usize,
    /// Reduced points that could not be read (no coordinates), by name.
    pub skipped: Vec<String>,
}

impl SurveyJob {
    /// How many points come from `source`.
    pub fn count(&self, source: PointSource) -> usize {
        self.points.iter().filter(|p| p.source == source).count()
    }
}
