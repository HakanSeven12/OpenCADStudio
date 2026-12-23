//! The set-out table.
//!
//! The table has a station every so often along the alignment, and at every
//! key point of the horizontal alignment and of the profile. At each station
//! the centre line is set out, and so are the offsets to the left and to the
//! right, each with its own fall of level if the surveyor wants one.

use super::horizontal::Horizontal;
use super::vertical::VerticalProfile;
use std::fmt;

/// An offset from the centre line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    /// The distance from the centre line, in metres.
    pub distance: f64,
    /// The fall of the level per hundred of offset, if the level changes.
    /// A positive number means the level falls away from the centre line.
    /// None means the offset is at the same level as the centre line.
    pub crossfall_percent: Option<f64>,
}

/// What the surveyor wants set out.
#[derive(Clone, Debug, PartialEq)]
pub struct SetoutSpec {
    /// The distance between stations along the alignment, in metres.
    pub interval: f64,
    /// The offsets to the left of the alignment, the far ones last.
    pub left: Vec<Offset>,
    /// The offsets to the right of the alignment, the far ones last.
    pub right: Vec<Offset>,
    /// The name of the profile the levels come from. None means no levels.
    pub profile: Option<String>,
}

/// A point to set out at a station.
#[derive(Clone, Debug, PartialEq)]
pub struct SetoutPoint {
    /// The offset from the centre line, positive to the right.
    pub offset: f64,
    /// The east of the point.
    pub easting: f64,
    /// The north of the point.
    pub northing: f64,
    /// The level of the point, if there is a profile.
    pub level: Option<f64>,
    /// The bearing of the alignment at the point.
    pub bearing: f64,
    /// The radius of the curve at the point, if there is one.
    pub radius: Option<f64>,
}

/// A station of the set-out table.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// The chainage the surveyor reads.
    pub chainage: f64,
    /// The distance along the alignment to the station.
    pub along: f64,
    /// The names of the key points at the station, if there are any.
    pub key_points: Vec<String>,
    /// What the station is, in words.
    pub description: String,
    /// The points to set out at the station.
    pub points: Vec<SetoutPoint>,
}

/// The set-out table.
#[derive(Clone, Debug, PartialEq)]
pub struct SetoutTable {
    /// The stations, in order along the alignment.
    pub stations: Vec<Station>,
}

/// What can go wrong when the table is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The interval is not a positive number.
    BadInterval(f64),
    /// The profile named in the request is not in the alignment.
    NoProfile(String),
    /// The alignment could not be worked out.
    Horizontal(super::horizontal::Error),
}

impl From<super::horizontal::Error> for Error {
    fn from(error: super::horizontal::Error) -> Self {
        Error::Horizontal(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadInterval(interval) => {
                write!(f, "the interval {interval} is not a positive number")
            }
            Error::NoProfile(name) => write!(f, "there is no profile called {name}"),
            Error::Horizontal(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

/// Works out the set-out table of an alignment.
pub fn build(
    horizontal: &Horizontal,
    profile: Option<&VerticalProfile>,
    spec: &SetoutSpec,
) -> Result<SetoutTable, Error> {
    if !spec.interval.is_finite() || spec.interval <= 0.0 {
        return Err(Error::BadInterval(spec.interval));
    }
    // The stations: a regular interval, then every key point.
    let mut stations: Vec<(f64, Option<String>, String)> = Vec::new();
    // Each station is the distance along the alignment, the names of any key
    // points there, and what the station is.
    let mut along = 0.0;
    while along < horizontal.length {
        stations.push((along, None, String::new()));
        along += spec.interval;
    }
    if (horizontal.length - stations.last().map(|s| s.0).unwrap_or(0.0)).abs() > 1e-9 {
        stations.push((horizontal.length, None, String::new()));
    }
    for key_point in &horizontal.key_points {
        stations.push((
            key_point.along,
            Some(key_point.name.clone()),
            key_point.description.clone(),
        ));
    }
    if let Some(profile) = profile {
        for key_point in profile.key_points() {
            // A profile chainage is a distance along, not the chainage read.
            let along = key_point.chainage - horizontal.chainages.start;
            if (-1e-9..=horizontal.length + 1e-9).contains(&along) {
                stations.push((
                    along.clamp(0.0, horizontal.length),
                    Some(key_point.name.clone()),
                    key_point.description.clone(),
                ));
            }
        }
    }
    stations.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // The same station may come up twice, from the interval and a key point,
    // and it may be more than one key point at once.
    let mut merged: Vec<(f64, Vec<String>, String)> = Vec::new();
    for station in stations {
        match merged.last_mut() {
            Some(last) if (last.0 - station.0).abs() < 1e-6 => {
                if let Some(name) = station.1 {
                    if !last.1.contains(&name) {
                        last.1.push(name);
                    }
                }
                if last.2.is_empty() {
                    last.2 = station.2;
                }
            }
            _ => merged.push((station.0, station.1.into_iter().collect(), station.2)),
        }
    }
    let mut rows: Vec<Station> = Vec::new();
    for (along, key_points, description) in merged {
        let chainage = horizontal.chainages.chainage_at(along);
        let on_profile = horizontal.chainages.profile_chainage_at(along);
        let centre = match horizontal.point_at_along(along, 0.0) {
            Ok(centre) => centre,
            Err(super::horizontal::Error::Unread { .. }) => {
                // On a part not read: the station is named, nothing is set out.
                let index = horizontal.element_index_at(along).unwrap_or(0);
                rows.push(Station {
                    chainage,
                    along,
                    key_points,
                    description: super::report::element_name(&horizontal.elements[index].kind),
                    points: Vec::new(),
                });
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let centre_level = match profile {
            Some(profile) => profile.level_at(on_profile).ok(),
            None => None,
        };
        let mut points: Vec<SetoutPoint> = Vec::new();
        points.push(SetoutPoint {
            offset: 0.0,
            easting: centre.easting,
            northing: centre.northing,
            level: centre_level,
            bearing: centre.bearing,
            radius: centre.radius,
        });
        for offset in &spec.left {
            points.push(offset_point(horizontal, profile, along, on_profile, *offset, -1.0)?);
        }
        for offset in &spec.right {
            points.push(offset_point(horizontal, profile, along, on_profile, *offset, 1.0)?);
        }
        let text = if description.is_empty() {
            element_text(horizontal, along)
        } else {
            description
        };
        rows.push(Station {
            chainage,
            along,
            key_points,
            description: text,
            points,
        });
    }
    Ok(SetoutTable { stations: rows })
}

/// The point at one offset of a station.
fn offset_point(
    horizontal: &Horizontal,
    profile: Option<&VerticalProfile>,
    along: f64,
    on_profile: f64,
    offset: Offset,
    side: f64,
) -> Result<SetoutPoint, super::horizontal::Error> {
    let signed = side * offset.distance;
    let point = horizontal.point_at_along(along, signed)?;
    let level = match (profile, offset.crossfall_percent) {
        (Some(profile), Some(crossfall)) => profile
            .level_at(on_profile)
            .ok()
            .map(|centre| centre - crossfall / 100.0 * offset.distance),
        (Some(profile), None) => profile.level_at(on_profile).ok(),
        (None, _) => None,
    };
    Ok(SetoutPoint {
        offset: signed,
        easting: point.easting,
        northing: point.northing,
        level,
        bearing: point.bearing,
        radius: point.radius,
    })
}

/// What the alignment is doing at a station, in words.
fn element_text(horizontal: &Horizontal, along: f64) -> String {
    match horizontal.element_index_at(along) {
        Some(index) => match horizontal.elements[index].kind {
            super::horizontal::ElementKind::Straight => "straight".to_string(),
            super::horizontal::ElementKind::Arc(_) => "arc".to_string(),
            ref kind => super::report::element_name(kind),
        },
        None => String::new(),
    }
}
