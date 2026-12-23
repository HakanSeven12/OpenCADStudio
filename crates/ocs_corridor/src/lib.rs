//! Open CAD Studio's corridor engine: what a corridor is when it is
//! rebuilt. A baseline (an alignment and one of its profiles) carries
//! regions, a region applies an assembly at stations, and each station gets
//! the assembly's points, links and shapes.
//!
//! The corridor's record is read and written by the drawing codec; this
//! crate works on plain numbers and knows nothing of the drawing. The rules
//! marked *measured* were compared with corridors the host application built
//! (`crates/ocs_model/tests/corridor_build.rs` repeats the comparison).

pub mod path;
pub mod profile;
pub mod section;
pub mod stations;

pub use path::{Path, PathPiece, PieceKind, Placed};
pub use profile::{Profile, Pvi};
pub use section::{Assembly, Link, Node, Point, Section, Shape, Subassembly};
pub use stations::{stations, CurveSpacing, Frequency};

/// Why a corridor cannot be worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error(message.into())
}

/// A region: an assembly applied over a station range.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub start: f64,
    pub end: f64,
    pub frequency: Frequency,
    pub assembly: Assembly,
    /// Stations the region gets besides, where they fall in its range:
    /// those added by hand, superelevation's critical stations, targets'
    /// corners.
    pub extra_stations: Vec<f64>,
}

/// A baseline with its regions.
#[derive(Debug, Clone, PartialEq)]
pub struct Baseline {
    pub path: Path,
    pub profile: Profile,
    pub regions: Vec<Region>,
}

/// A region as built: its sections in station order.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltRegion {
    pub sections: Vec<Section>,
}

/// A line along the road through the points of one code.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureLine {
    pub code: String,
    /// Station, offset and elevation of each vertex.
    pub points: Vec<[f64; 3]>,
}

impl BuiltRegion {
    /// The feature lines: each coded point of each subassembly joined from
    /// section to section. Points that several subassemblies share make one
    /// line.
    pub fn feature_lines(&self) -> Vec<FeatureLine> {
        let Some(first) = self.sections.first() else {
            return Vec::new();
        };
        let mut lines: Vec<FeatureLine> = Vec::new();
        for (n, node) in first.subassemblies.iter().enumerate() {
            for (i, point) in node.shape.points.iter().enumerate() {
                if point.codes.is_empty() {
                    continue;
                }
                let points: Vec<[f64; 3]> = self
                    .sections
                    .iter()
                    .filter_map(|s| {
                        let p = s.subassemblies.get(n)?.shape.points.get(i)?;
                        Some([s.station, p.offset, p.elevation])
                    })
                    .collect();
                for code in &point.codes {
                    if !lines.iter().any(|l| l.code == *code && l.points == points) {
                        lines.push(FeatureLine {
                            code: code.clone(),
                            points: points.clone(),
                        });
                    }
                }
            }
        }
        lines
    }
}

impl Baseline {
    /// Builds every region.
    pub fn build(&self) -> Result<Vec<BuiltRegion>, Error> {
        self.regions
            .iter()
            .map(|r| {
                r.assembly.check()?;
                let at = stations(
                    &self.path,
                    &self.profile,
                    r.start,
                    r.end,
                    &r.frequency,
                    &r.extra_stations,
                )?;
                let sections = at.into_iter().map(|s| r.assembly.apply(s)).collect();
                Ok(BuiltRegion { sections })
            })
            .collect()
    }

    /// Where a section's point lies in the drawing: `offset` to the right
    /// of the baseline, `elevation` above its profile. `None` off the
    /// baseline. A station the profile does not reach counts from elevation
    /// 0 (measured).
    pub fn world(&self, station: f64, offset: f64, elevation: f64) -> Option<[f64; 3]> {
        let at = self.path.at(station)?;
        let base = self.profile.elevation(station).unwrap_or(0.0);
        Some([
            at.point[0] + at.direction[1] * offset,
            at.point[1] - at.direction[0] * offset,
            base + elevation,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_point_makes_one_feature_line() {
        let at = |offset, code: &str| Point {
            offset,
            elevation: 0.0,
            codes: vec![code.into()],
        };
        let node = |parent, points| Node {
            key: 1,
            parent,
            shape: Shape {
                points,
                ..Shape::default()
            },
        };
        let assembly = Assembly {
            nodes: vec![
                node(None, vec![at(0.0, "Crown"), at(3.0, "ETW")]),
                node(Some((0, 1)), vec![at(0.0, "ETW"), at(1.0, "EPS")]),
            ],
        };
        let sections = vec![assembly.apply(0.0), assembly.apply(10.0)];
        let lines = BuiltRegion { sections }.feature_lines();
        let codes: Vec<&str> = lines.iter().map(|l| l.code.as_str()).collect();
        assert_eq!(codes, ["Crown", "ETW", "EPS"]);
        assert_eq!(lines[2].points, [[0.0, 4.0, 0.0], [10.0, 4.0, 0.0]]);
    }
}
