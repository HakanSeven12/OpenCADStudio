//! The cross section at a chainage: a line square to the alignment, a typed
//! width to the left and to the right, cut through every surface. A surface
//! comes back as the pieces of it the line passes over.

use ocs_tin::{TriangleCut, Vector2};

use crate::modules::civil::cutfill::alignment::{left_of, right_of, Alignment};

/// A surface ready to be cut many times, with its name.
pub struct Surface {
    pub name: String,
    pub cutter: TriangleCut,
}

/// A point of a surface in a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Negative to the left of the alignment.
    pub offset: f64,
    pub level: f64,
}

/// One surface across a section: a run of points for each piece of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub name: String,
    pub pieces: Vec<Vec<Point>>,
}

/// A cross section.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Raw chainage.
    pub chainage: f64,
    /// The plan ends of the section, left then right.
    pub ends: [[f64; 2]; 2],
    /// The direction of travel there, anticlockwise from east, in radians.
    pub heading: f64,
    pub left: f64,
    pub right: f64,
    pub lines: Vec<Line>,
}

impl Section {
    pub fn line(&self, name: &str) -> Option<&Line> {
        self.lines.iter().find(|l| l.name == name)
    }
}

/// The section at `chainage`, `left` and `right` wide.
pub fn cut(line: &dyn Alignment, chainage: f64, left: f64, right: f64, surfaces: &[Surface]) -> Result<Section, String> {
    if !(left.is_finite() && right.is_finite() && left >= 0.0 && right >= 0.0 && left + right > 0.0) {
        return Err(crate::t!("The section widths must be zero or more, and not both zero.").into_owned());
    }
    let p = line.at(chainage).ok_or_else(|| crate::tf!("Chainage {} is not on the alignment.", chainage).into_owned())?;
    let (l, r) = (left_of(p.direction), right_of(p.direction));
    let ends = [[p.east + l[0] * left, p.north + l[1] * left], [p.east + r[0] * right, p.north + r[1] * right]];
    let across = [Vector2::new(ends[0][0], ends[0][1]), Vector2::new(ends[1][0], ends[1][1])];
    let mut lines = Vec::with_capacity(surfaces.len());
    for s in surfaces {
        let runs = s.cutter.cut(&across).map_err(|e| e.0)?;
        let pieces = runs.iter().map(|run| run.iter().map(|q| Point { offset: q.chainage - left, level: q.position.z }).collect::<Vec<_>>()).filter(|run| run.len() > 1).collect();
        lines.push(Line { name: s.name.clone(), pieces });
    }
    Ok(Section { chainage, ends, heading: p.direction[1].atan2(p.direction[0]), left, right, lines })
}
