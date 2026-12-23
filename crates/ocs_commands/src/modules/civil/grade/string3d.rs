//! A named 3D line: the kerb, the barrier, the edge of the subgrade.
//!
//! The line is a chain of straights and arcs in plan, with a level at each
//! end of each piece. The plan geometry follows the rule the program's own
//! strings use (`ocs_survey::conform::string`): a bulge on a vertex gives
//! the arc that stands in for the straight between the vertices either
//! side of it.

use std::f64::consts::TAU;

pub use ocs_survey::conform::string::Vertex;

use super::error::Error;
use super::geom::PlanLine;

/// A bulge this small means a straight piece: the machine cannot tell it
/// from one, and a straight is what it is.
const FLAT: f64 = 1e-12;

/// Two meetings closer together than this are one meeting: the machine
/// cannot tell them apart at the size of the drawing.
const SAME: f64 = 1e-9;

/// A meeting this close to the end of a piece is at the end of it: a
/// string that ends square to the end of the alignment ends a hair beyond
/// it, because of the rounding of the machine. A tenth of a millimetre.
const END_SLACK: f64 = 1e-4;

/// A named 3D line: a chain of pieces in plan, with a level at each end of
/// each piece.
#[derive(Clone, Debug)]
pub struct String3d {
    /// The name the line is known by.
    pub name: String,
    /// Its vertices: the ends of its pieces.
    pub vertices: Vec<Vertex>,
    /// Whether the line has levels. A line without levels is a line in
    /// the plan only: only its position counts, and the level always
    /// comes from the grade.
    pub levels: bool,
    /// The first vertex, the origin the pieces are measured from.
    origin: [f64; 2],
    pieces: Vec<Piece>,
    /// For each piece, the middle of it and how far it reaches: the
    /// circle that holds it. It is kept apart from the pieces, because
    /// the section is taken at every chainage and this is what is looked
    /// at then: most pieces are nowhere near the section line.
    reaches: Vec<[f64; 3]>,
    length: f64,
}

/// A piece of a line: a straight or a circular arc in plan, with the level
/// at each end.
#[derive(Clone, Copy, Debug)]
struct Piece {
    /// The plan start of the piece, from the origin of the line.
    a: [f64; 2],
    /// The plan end of the piece, from the origin of the line.
    b: [f64; 2],
    /// The level at the start.
    za: f64,
    /// The level at the end.
    zb: f64,
    /// The distance along the line to the start of the piece.
    from: f64,
    /// The length of the piece in plan.
    length: f64,
    /// The way the piece runs at its start: a unit vector.
    start: [f64; 2],
    /// The arc, when the piece is not straight.
    arc: Option<Arc>,
}

/// A circular arc in plan: its centre, its radius, the angle of its start
/// from the centre, and the angle it sweeps (anticlockwise is positive).
#[derive(Clone, Copy, Debug)]
struct Arc {
    centre: [f64; 2],
    radius: f64,
    start: f64,
    sweep: f64,
}

/// A point of a line: where it is, its level there, and the direction it
/// runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtPoint {
    pub east: f64,
    pub north: f64,
    pub level: f64,
    pub direction: [f64; 2],
}

/// Where a line meets a straight line in plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    /// Where they meet.
    pub point: [f64; 2],
    /// The level of the line there.
    pub level: f64,
    /// How far along the line the meeting is.
    pub along: f64,
    /// The direction the line runs there.
    pub tangent: [f64; 2],
    /// How far along the straight line the meeting is.
    pub parameter: f64,
}

impl Piece {
    /// The point of the piece `s` metres along it, from the origin.
    fn point(&self, s: f64) -> [f64; 2] {
        match self.arc {
            None => {
                let t = self.tangent(0.0);
                [self.a[0] + t[0] * s, self.a[1] + t[1] * s]
            }
            Some(arc) => {
                let phi = arc.start + arc.sweep.signum() * s / arc.radius;
                [
                    arc.centre[0] + arc.radius * phi.cos(),
                    arc.centre[1] + arc.radius * phi.sin(),
                ]
            }
        }
    }

    /// The direction the piece runs at `s` metres along it.
    fn tangent(&self, s: f64) -> [f64; 2] {
        match self.arc {
            None => {
                let d = [self.b[0] - self.a[0], self.b[1] - self.a[1]];
                [d[0] / self.length, d[1] / self.length]
            }
            Some(arc) => {
                let phi = arc.start + arc.sweep.signum() * s / arc.radius;
                let k = arc.sweep.signum();
                [-k * phi.sin(), k * phi.cos()]
            }
        }
    }

    /// The level of the piece `s` metres along it.
    fn level(&self, s: f64) -> f64 {
        self.za + (self.zb - self.za) * (s / self.length)
    }

    /// Where the piece meets the straight line `line`: the distances
    /// along the piece.
    fn crossings(&self, line: &PlanLine) -> Vec<f64> {
        match self.arc {
            None => {
                let step = line.side_step(self.start);
                if step == 0.0 {
                    return Vec::new();
                }
                // The piece meets the line only when its two ends are on
                // different sides of it, or within a hair of it. Most
                // pieces are not, and the division is only worth doing
                // for those that are.
                let before = line.side_of(self.a);
                let near = step * END_SLACK;
                let far = -step * (self.length + END_SLACK);
                let (low, high) = if near <= far { (near, far) } else { (far, near) };
                if before < low || before > high {
                    return Vec::new();
                }
                let s = -before / step;
                if s.is_finite() {
                    vec![s.clamp(0.0, self.length)]
                } else {
                    Vec::new()
                }
            }
            Some(arc) => {
                // The piece is on the line where its radius reaches across
                // the line: solved in closed form, so the meeting is exact.
                let n = [-line.direction[1], line.direction[0]];
                let d = (arc.centre[0] - line.origin[0]) * n[0]
                    + (arc.centre[1] - line.origin[1]) * n[1];
                let ratio = -d / arc.radius;
                if !ratio.is_finite() || !(-1.0..=1.0).contains(&ratio) {
                    return Vec::new();
                }
                let theta = ratio.acos();
                let beta = n[1].atan2(n[0]);
                let k = arc.sweep.signum();
                // The angles of the meetings on the circle. The two are
                // the same meeting when the line touches the circle.
                let mut angles: Vec<f64> = Vec::new();
                for phi in [beta + theta, beta - theta] {
                    let same = angles.iter().any(|a| {
                        let apart = (a - phi).abs();
                        apart < SAME || (apart - TAU).abs() < SAME
                    });
                    if !same {
                        angles.push(phi);
                    }
                }
                // A whole turn of the circle: the piece may lie over the
                // end of the turn, and the distance along the piece to
                // the meeting is then taken over the end of it as well.
                let period = TAU * arc.radius;
                let mut out: Vec<f64> = Vec::new();
                for phi in angles {
                    let raw = (phi - arc.start) * arc.radius / k;
                    for turn in -2..=2 {
                        let s = raw + turn as f64 * period;
                        // A meeting a hair before the start of the piece or
                        // a hair past the end of it is at the end of it:
                        // the rounding of the machine. The meeting at the
                        // very start of a line is often lost to it, and
                        // then the line is not there at the chainage it
                        // starts at.
                        if s >= -END_SLACK
                            && s <= self.length + END_SLACK
                            && !out.iter().any(|v| (v - s).abs() < SAME)
                        {
                            out.push(s.clamp(0.0, self.length));
                        }
                    }
                }
                out
            }
        }
    }
}

/// The middle of each piece and how far it reaches: the circle that
/// holds it. A straight piece is held by the circle on its middle, with
/// the half of its length as the radius, and an arc by its own circle.
fn reaches(pieces: &[Piece]) -> Vec<[f64; 3]> {
    pieces
        .iter()
        .map(|piece| match piece.arc {
            None => [
                (piece.a[0] + piece.b[0]) / 2.0,
                (piece.a[1] + piece.b[1]) / 2.0,
                piece.length / 2.0 + END_SLACK,
            ],
            Some(arc) => [arc.centre[0], arc.centre[1], arc.radius + END_SLACK],
        })
        .collect()
}

impl String3d {
    /// The line through the vertices, known by the name `name`.
    pub fn new(name: &str, vertices: Vec<Vertex>) -> Result<String3d, Error> {
        if vertices.len() < 2 {
            return Err(Error::Settings("a string needs at least two vertices".into()));
        }
        for v in &vertices {
            if !(v.east.is_finite() && v.north.is_finite() && v.level.is_finite()) {
                return Err(Error::Settings("the vertices of a string must be numbers".into()));
            }
        }
        // Vertices on top of each other are one vertex.
        let mut points: Vec<Vertex> = Vec::with_capacity(vertices.len());
        for v in vertices {
            match points.last_mut() {
                Some(last) if (v.east - last.east).hypot(v.north - last.north) < SAME => {
                    last.bulge = v.bulge;
                }
                _ => points.push(v),
            }
        }
        if points.len() < 2 {
            return Err(Error::Settings(
                "a string needs two vertices apart in plan".into(),
            ));
        }
        let origin = [points[0].east, points[0].north];
        let mut pieces: Vec<Piece> = Vec::with_capacity(points.len() - 1);
        let mut from = 0.0;
        for w in points.windows(2) {
            let a = [w[0].east - origin[0], w[0].north - origin[1]];
            let b = [w[1].east - origin[0], w[1].north - origin[1]];
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            if chord < SAME {
                continue;
            }
            let bulge = w[0].bulge;
            let (arc, length) = if bulge.abs() < FLAT || !bulge.is_finite() {
                (None, chord)
            } else {
                let sweep = 4.0 * bulge.atan();
                let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let left = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
                let h = chord / 2.0 * (1.0 - bulge * bulge) / (2.0 * bulge);
                let centre = [mid[0] + left[0] * h, mid[1] + left[1] * h];
                let start = (a[1] - centre[1]).atan2(a[0] - centre[0]);
                (
                    Some(Arc {
                        centre,
                        radius,
                        start,
                        sweep,
                    }),
                    radius * sweep.abs(),
                )
            };
            // The way the piece runs at its start: the piece is
            // straight, or the arc starts here.
            let start = match &arc {
                None => [(b[0] - a[0]) / chord, (b[1] - a[1]) / chord],
                Some(arc) => {
                    let k = arc.sweep.signum();
                    [-k * arc.start.sin(), k * arc.start.cos()]
                }
            };
            pieces.push(Piece {
                a,
                b,
                za: w[0].level,
                zb: w[1].level,
                from,
                length,
                start,
                arc,
            });
            from += length;
        }
        if pieces.is_empty() {
            return Err(Error::Settings(
                "a string needs two vertices apart in plan".into(),
            ));
        }
        Ok(String3d {
            name: name.to_string(),
            vertices: points,
            levels: true,
            origin,
            reaches: reaches(&pieces),
            pieces,
            length: from,
        })
    }

    /// The same line, without levels: a line in the plan only.
    pub fn without_levels(mut self) -> String3d {
        self.levels = false;
        self
    }

    /// The length of the line in plan.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// The point of the line `along` metres along it, with its level and
    /// the direction it runs there; none past either end.
    pub fn at(&self, along: f64) -> Option<AtPoint> {
        if !along.is_finite() || along < 0.0 || along > self.length {
            return None;
        }
        let piece = self.pieces.iter().find(|p| along <= p.from + p.length)?;
        let s = along - piece.from;
        let point = piece.point(s);
        Some(AtPoint {
            east: point[0] + self.origin[0],
            north: point[1] + self.origin[1],
            level: piece.level(s),
            direction: piece.tangent(s),
        })
    }

    /// Where the line meets the straight line `line`, in the order it
    /// comes along the line.
    pub fn crossings(&self, line: &PlanLine) -> Vec<Crossing> {
        // The pieces are measured from the first vertex of the line, so
        // the line is measured from there too: the drawing is a long way
        // from the origin and the rounding of the machine is kept small.
        let line = PlanLine {
            origin: [
                line.origin[0] - self.origin[0],
                line.origin[1] - self.origin[1],
            ],
            direction: line.direction,
        };
        let mut out: Vec<Crossing> = Vec::new();
        for (index, piece) in self.pieces.iter().enumerate() {
            // A piece can only meet the line when the line comes within
            // its reach: most of them do not, and the rest of the piece
            // is not looked at.
            let reach = self.reaches[index];
            if line.side_of([reach[0], reach[1]]).abs() > reach[2] {
                continue;
            }
            for s in piece.crossings(&line) {
                let along = piece.from + s;
                // A meeting at the end of a piece is the meeting at the
                // start of the next: it is one meeting, not two.
                if out.last().is_some_and(|l: &Crossing| (l.along - along).abs() < SAME) {
                    continue;
                }
                let relative = piece.point(s);
                let point = [
                    relative[0] + self.origin[0],
                    relative[1] + self.origin[1],
                ];
                out.push(Crossing {
                    point,
                    level: if self.levels { piece.level(s) } else { 0.0 },
                    along,
                    tangent: piece.tangent(s),
                    parameter: line.parameter_of(relative),
                });
            }
        }
        out
    }
}
