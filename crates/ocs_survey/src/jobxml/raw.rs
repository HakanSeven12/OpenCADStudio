//! The raw observations of a JobXML file: total station shots with their
//! stations, orientations, targets and atmosphere; GNSS vectors with their
//! bases, antennas, covariances and pole tilt; and the coordinate system.

use super::{child, is_deleted, number, text_of, within_depth, ReadError, MAX_DEPTH};
use crate::observations::*;
use roxmltree::Node;

/// The raw observations of the JobXML text `text`, in the order stored.
pub fn read_observations(text: &str) -> Result<Observations, ReadError> {
    if !within_depth(text, MAX_DEPTH) {
        return Err(ReadError::Xml(format!(
            "elements nested deeper than {MAX_DEPTH}"
        )));
    }
    let doc = roxmltree::Document::parse(text).map_err(|e| ReadError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "JOBFile" {
        return Err(ReadError::NotJobXml);
    }
    let mut out = Observations {
        coordinate_system: child(root, "Environment")
            .and_then(|e| child(e, "CoordinateSystem"))
            .map(coordinate_system)
            .unwrap_or_default(),
        ..Default::default()
    };
    let Some(book) = child(root, "FieldBook") else {
        return Ok(out);
    };
    // Antennas and references are looked up by id from the GNSS points.
    let mut antennas = std::collections::HashMap::new();
    let mut references = std::collections::HashMap::new();
    for r in book.children().filter(Node::is_element) {
        let Some(id) = r.attribute("ID").map(str::to_string) else {
            continue;
        };
        match r.tag_name().name() {
            "AntennaRecord" => {
                antennas.insert(
                    id,
                    (
                        number(r, "ReducedHeight").unwrap_or(0.0),
                        number(r, "MeasuredHeight"),
                    ),
                );
            }
            "ReferenceRecord" => {
                references.insert(
                    id,
                    (
                        text_of(r, "PointName").unwrap_or_default(),
                        text_of(r, "AntennaID"),
                    ),
                );
            }
            "AtmosphereRecord" => {
                out.atmospheres.insert(id, atmosphere(r));
            }
            "InstrumentRecord" => {
                out.instruments.insert(id, instrument(r));
            }
            "StationRecord" => {
                out.stations.insert(id, station(r));
            }
            "BackBearingRecord" => {
                out.orientations.insert(
                    id,
                    Orientation {
                        station_record: text_of(r, "StationRecordID"),
                        station: text_of(r, "Station").unwrap_or_default(),
                        backsight: text_of(r, "BackSight"),
                        correction: number(r, "OrientationCorrection").unwrap_or(0.0),
                        face1_reading: number(r, "Face1HorizontalCircle"),
                        face2_reading: number(r, "Face2HorizontalCircle"),
                    },
                );
            }
            "TargetRecord" => {
                out.targets.insert(
                    id,
                    Target {
                        height: number(r, "TargetHeight").unwrap_or(0.0),
                        measured_height: child(r, "RawTargetHeight")
                            .and_then(|h| number(h, "MeasuredHeight")),
                        prism_constant: number(r, "PrismConstant").unwrap_or(0.0),
                        prism_type: text_of(r, "PrismType"),
                    },
                );
            }
            "PointRecord" => {
                let name = text_of(r, "Name").unwrap_or_default();
                if let Some(w) = child(r, "WGS84").filter(|_| !is_deleted(r)) {
                    if let (Some(latitude), Some(longitude)) =
                        (number(w, "Latitude"), number(w, "Longitude"))
                    {
                        out.geodetic_points.push((
                            id.clone(),
                            name.clone(),
                            Geodetic {
                                latitude,
                                longitude,
                                height: number(w, "Height"),
                            },
                        ));
                    }
                }
                let mean = child(r, "MTA");
                let measurement = if let Some(c) = child(r, "Circle").or(mean) {
                    let (Some(horizontal_circle), Some(vertical_circle)) =
                        (number(c, "HorizontalCircle"), number(c, "VerticalCircle"))
                    else {
                        continue;
                    };
                    Measurement::TotalStation(TotalStationShot {
                        horizontal_circle,
                        vertical_circle,
                        slope_distance: number(c, "EDMDistance"),
                        face: text_of(c, "Face"),
                        horizontal_error: number(c, "HorizontalCircleStandardError"),
                        vertical_error: number(c, "VerticalCircleStandardError"),
                        distance_error: number(c, "EDMDistanceStandardError"),
                        station_id: text_of(r, "StationID"),
                        orientation_id: text_of(r, "BackBearingID"),
                        target_id: text_of(r, "TargetID"),
                        mean_of: mean.map(|m| {
                            [
                                "NumberOfHorizontalAngles",
                                "NumberOfVerticalAngles",
                                "NumberOfDistances",
                            ]
                            .map(|t| number(m, t).map_or(0, |n| n as u32))
                        }),
                    })
                } else if let Some(d) = child(r, "ECEFDeltas") {
                    let (Some(dx), Some(dy), Some(dz)) = (
                        number(d, "DeltaX"),
                        number(d, "DeltaY"),
                        number(d, "DeltaZ"),
                    ) else {
                        continue;
                    };
                    let (base, base_antenna) = text_of(r, "ReferenceRecordID")
                        .and_then(|id| references.get(&id).cloned())
                        .unwrap_or_default();
                    let base_antenna_height = base_antenna
                        .and_then(|id| antennas.get(&id))
                        .map_or(0.0, |a| a.0);
                    let (antenna_height, measured_antenna_height) = text_of(r, "AntennaID")
                        .and_then(|id| antennas.get(&id).copied())
                        .unwrap_or((0.0, None));
                    let qc2 = child(r, "QualityControl2");
                    let covariance = qc2.and_then(|q| {
                        Some([
                            number(q, "VCVxx")?,
                            number(q, "VCVxy")?,
                            number(q, "VCVxz")?,
                            number(q, "VCVyy")?,
                            number(q, "VCVyz")?,
                            number(q, "VCVzz")?,
                        ])
                    });
                    Measurement::Gnss(GnssVector {
                        base: if base.is_empty() {
                            text_of(r, "RTK_Base").unwrap_or_default()
                        } else {
                            base
                        },
                        base_antenna_height,
                        delta: [dx, dy, dz],
                        covariance,
                        error_scale: qc2.and_then(|q| number(q, "ErrorScale")),
                        antenna_height,
                        measured_antenna_height,
                        tilt: tilt(r),
                        quality: quality(r),
                    })
                } else {
                    continue;
                };
                let computed = child(r, "ComputedGrid")
                    .or_else(|| child(r, "Grid"))
                    .and_then(|g| {
                        Some(Grid {
                            east: number(g, "East")?,
                            north: number(g, "North")?,
                            elevation: number(g, "Elevation"),
                        })
                    });
                out.observations.push(Observation {
                    record_id: id,
                    point: name,
                    code: text_of(r, "Code").unwrap_or_default(),
                    classification: text_of(r, "Classification"),
                    method: text_of(r, "Method"),
                    deleted: is_deleted(r),
                    measurement,
                    computed,
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

fn flag(node: Node, tag: &str) -> bool {
    text_of(node, tag).is_some_and(|t| t.eq_ignore_ascii_case("true"))
}

fn atmosphere(r: Node) -> Atmosphere {
    Atmosphere {
        ppm: number(r, "PPM").unwrap_or(0.0),
        pressure: number(r, "Pressure"),
        temperature: number(r, "Temperature"),
        curvature_correction: flag(r, "ApplyEarthCurvatureCorrection"),
        refraction_correction: flag(r, "ApplyRefractionCorrection"),
        refraction_coefficient: number(r, "RefractionCoefficient").unwrap_or(0.13),
    }
}

fn instrument(r: Node) -> Instrument {
    Instrument {
        model: text_of(r, "Model"),
        serial: text_of(r, "Serial"),
        horizontal_angle_precision: number(r, "HorizontalAnglePrecision"),
        vertical_angle_precision: number(r, "VerticalAnglePrecision"),
        edm_precision: number(r, "EDMPrecision"),
        edm_ppm: number(r, "EDMppm"),
        centring_error: number(r, "CenteringError"),
    }
}

fn station(r: Node) -> Station {
    Station {
        name: text_of(r, "StationName").unwrap_or_default(),
        instrument_height: number(r, "TheodoliteHeight").unwrap_or(0.0),
        measured_height: child(r, "RawTheodoliteHeight").and_then(|h| number(h, "MeasuredHeight")),
        scale_factor: number(r, "ScaleFactor").unwrap_or(1.0),
        instrument_id: text_of(r, "InstrumentID"),
        atmosphere_id: text_of(r, "AtmosphereID"),
        kind: text_of(r, "StationType"),
    }
}

fn tilt(r: Node) -> Option<Attitude> {
    let a = child(r, "DeviceAxisOrientation").and_then(|d| child(d, "Attitude"))?;
    Some(Attitude {
        pitch: number(a, "Pitch")?,
        roll: number(a, "Roll")?,
        yaw: number(a, "Yaw")?,
    })
}

fn quality(r: Node) -> GnssQuality {
    let Some(q) = child(r, "QualityControl1") else {
        return GnssQuality::default();
    };
    GnssQuality {
        satellites: text_of(q, "NumberOfSatellites").and_then(|s| s.parse().ok()),
        pdop: number(q, "PDOP"),
        hdop: number(q, "HDOP"),
        vdop: number(q, "VDOP"),
        horizontal_sd: number(q, "HorizontalStandardDeviation"),
        vertical_sd: number(q, "VerticalStandardDeviation"),
    }
}

fn coordinate_system(cs: Node) -> CoordinateSystem {
    let projection = child(cs, "Projection")
        .filter(|p| text_of(*p, "Type").as_deref() == Some("TransverseMercator"))
        .and_then(|p| {
            Some(Projection {
                central_meridian: number(p, "CentralLongitude")?,
                origin_latitude: number(p, "CentralLatitude").unwrap_or(0.0),
                scale: number(p, "Scale")?,
                false_easting: number(p, "FalseEasting").unwrap_or(0.0),
                false_northing: number(p, "FalseNorthing").unwrap_or(0.0),
                sea_level_correction: flag(p, "ApplySeaLevelCorrection"),
            })
        });
    let scale_only = child(cs, "Projection")
        .filter(|p| text_of(*p, "Type").as_deref() == Some("ScaleOnly"))
        .map(|p| number(p, "Scale").unwrap_or(1.0));
    let kind = |tag: &str| child(cs, tag).and_then(|n| text_of(n, "Type"));
    CoordinateSystem {
        system: text_of(cs, "SystemName"),
        zone: text_of(cs, "ZoneName"),
        datum: text_of(cs, "DatumName"),
        projection,
        scale_only,
        local_site: kind("LocalSite"),
        horizontal_adjustment: kind("HorizontalAdjustment"),
        vertical_adjustment: kind("VerticalAdjustment"),
        geoid: child(cs, "VerticalAdjustment").and_then(|n| text_of(n, "GeoidName")),
    }
}
