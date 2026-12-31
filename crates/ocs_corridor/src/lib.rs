//! Open CAD Studio's corridor engine: what a corridor is when it is
//! rebuilt. A baseline (an alignment and one of its profiles) carries
//! regions, a region applies an assembly at stations, and each station gets
//! the assembly's points, links and shapes.
//!
//! The corridor's record is read and written by the drawing codec; this
//! crate works on plain numbers and knows nothing of the drawing. The rules
//! marked *measured* were compared with corridors the host application built
//! (`crates/ocs_model/tests/corridor_build.rs` repeats the comparison).

pub mod fit;
pub mod path;
pub mod profile;
pub mod section;
pub mod stations;

pub use fit::{Bare, Between, Fit, NoSlope, Site};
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
    /// section to section, broken where a section lacks the code. Points
    /// that several subassemblies share make one line.
    pub fn feature_lines(&self) -> Vec<FeatureLine> {
        let mut lines: Vec<FeatureLine> = Vec::new();
        let parts = self.sections.first().map_or(0, |s| s.subassemblies.len());
        for n in 0..parts {
            // The runs of this subassembly: the code, which of its points
            // with that code, the last section and the vertices.
            let mut runs: Vec<(FeatureLine, usize, usize)> = Vec::new();
            for (at, s) in self.sections.iter().enumerate() {
                let Some(part) = s.subassemblies.get(n) else {
                    continue;
                };
                let mut seen: Vec<&String> = Vec::new();
                for p in &part.shape.points {
                    let vertex = [s.station, p.offset, p.elevation];
                    for code in &p.codes {
                        let which = seen.iter().filter(|c| **c == code).count();
                        seen.push(code);
                        let open = runs
                            .iter_mut()
                            .find(|(l, w, last)| *w == which && last + 1 == at && l.code == *code);
                        if let Some((line, _, last)) = open {
                            line.points.push(vertex);
                            *last = at;
                        } else {
                            let line = FeatureLine {
                                code: code.clone(),
                                points: vec![vertex],
                            };
                            runs.push((line, which, at));
                        }
                    }
                }
            }
            for (line, ..) in runs {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
        lines
    }
}

impl Baseline {
    /// Builds every region on `site`.
    pub fn build(&self, site: &dyn Site) -> Result<Vec<BuiltRegion>, Error> {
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
                let sections = at.into_iter().map(|s| {
                    let base = self.profile.elevation(s).unwrap_or(0.0);
                    r.assembly.apply(s, self.path.at(s).as_ref(), base, site)
                });
                Ok(BuiltRegion {
                    sections: sections.collect(),
                })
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
            fit: None,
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
        let sections = [0.0, 10.0].map(|s| assembly.apply(s, None, 0.0, &Bare)).to_vec();
        let lines = BuiltRegion { sections }.feature_lines();
        let codes: Vec<&str> = lines.iter().map(|l| l.code.as_str()).collect();
        assert_eq!(codes, ["Crown", "ETW", "EPS"]);
        assert_eq!(lines[2].points, [[0.0, 4.0, 0.0], [10.0, 4.0, 0.0]]);
    }

    #[test]
    fn a_feature_line_breaks_where_the_code_is_missing() {
        let section = |station: f64, code: &str| Section {
            station,
            subassemblies: vec![Subassembly {
                key: 1,
                shape: Shape {
                    points: vec![Point {
                        codes: vec![code.into()],
                        ..Point::default()
                    }],
                    ..Shape::default()
                },
            }],
        };
        let sections = ["Cut", "Cut", "Fill", "Cut"].iter().zip([0.0, 1.0, 2.0, 3.0]);
        let sections = sections.map(|(c, s)| section(s, c)).collect();
        let lines = BuiltRegion { sections }.feature_lines();
        let runs: Vec<_> = lines.iter().map(|l| (l.code.as_str(), l.points.len())).collect();
        assert_eq!(runs, [("Cut", 2), ("Fill", 1), ("Cut", 1)]);
    }
}
