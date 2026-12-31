//! The horizontal geometry of an alignment: straights, arcs and transitions.
//!
//! An alignment comes either as a list of vertices with a corner at each
//! inner vertex ([`build`]) or as the pieces a drawing has, in their order
//! ([`from_pieces`]). This module turns that into the elements a surveyor walks:
//! straights, arcs and spirals, each with its own chainage, bearings and
//! coordinates, and it answers the two questions that matter on site: where
//! is the point at this chainage and offset, and what chainage and offset is
//! this point at.

use ocs_survey::alignment_in::{Alignment, Corner};
use super::angle::{bearing_of_heading, heading_of_bearing, wrap, wrap_signed};
use super::chainage::Chainages;
use super::spiral::{spiral_in_delta, spiral_out_delta, spiral_turn};
use super::transition::{Shape, Transition};
use std::f64::consts::FRAC_PI_2;
use std::fmt;

/// Which way a curve turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The curve turns to the left.
    Left,
    /// The curve turns to the right.
    Right,
    /// The alignment does not turn.
    None,
}

impl Side {
    /// The side of a turn, in radians, positive to the left.
    pub fn of_turn(turn: f64) -> Side {
        if turn > 0.0 {
            Side::Left
        } else if turn < 0.0 {
            Side::Right
        } else {
            Side::None
        }
    }
}

/// The kind of corner at an inner vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerKind {
    /// The straights meet at the vertex.
    Sharp,
    /// An arc tangent to the straights either side.
    Arc,
    /// Clothoids either side of an arc.
    Spiral,
    /// The segment from the vertex to the next is an arc through a point.
    ArcToNext,
}

/// The data of an arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcData {
    /// The centre of the arc, east and north.
    pub centre: [f64; 2],
    /// The radius of the arc.
    pub radius: f64,
    /// The turn of the arc in radians, positive to the left.
    pub turn: f64,
    /// The angle of the start point about the centre, in radians.
    pub start_angle: f64,
}

/// The data of a transition (a spiral).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpiralData {
    /// The parameter A of a clothoid, in metres; not a number for other shapes.
    pub parameter_a: f64,
    /// The tight radius of the spiral, in metres.
    pub radius: f64,
    /// The length of the spiral, in metres.
    pub length: f64,
    /// The turn of the spiral in radians, positive to the left.
    pub turn: f64,
    /// True when the curve tightens along it (the spiral at the start of
    /// a spiral-arc-spiral).
    pub spiral_in: bool,
    /// The shape of the transition.
    pub shape: Shape,
    /// The transition itself, placed where it starts: every place on it
    /// is worked out from this.
    pub transition: Transition,
}

/// Why a part of the alignment is not worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unread {
    /// A transition of a shape whose law is not known, by its code.
    UnknownShape(i32),
    /// A transition whose points match none of the shapes it could be.
    NotMatched,
    /// A part the drawing does not solve.
    NotSolved,
}

/// A clothoid's data, placed at the origin until its element places it.
fn clothoid(parameter_a: f64, radius: f64, length: f64, turn: f64, spiral_in: bool) -> Result<SpiralData, Error> {
    let k = turn.signum() / radius;
    let (k_start, k_end) = if spiral_in { (0.0, k) } else { (k, 0.0) };
    // Refused only for a length or a radius that is not a positive number.
    let transition = Transition::new(Shape::Clothoid, length, k_start, k_end, [0.0, 0.0], 0.0)
        .map_err(|_| Error::NotFinite)?;
    Ok(SpiralData {
        parameter_a,
        radius,
        length,
        turn,
        spiral_in,
        shape: Shape::Clothoid,
        transition,
    })
}

/// What an element of the alignment is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ElementKind {
    /// A straight between two points.
    Straight,
    /// An arc of constant radius.
    Arc(ArcData),
    /// A transition (a spiral) of any shape.
    Spiral(SpiralData),
    /// A part of the alignment that is not worked out: nothing is given
    /// along it.
    Unread(Unread),
}

/// One element of the alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// What the element is.
    pub kind: ElementKind,
    /// The east and north of the start of the element.
    pub start: [f64; 2],
    /// The east and north of the end of the element.
    pub end: [f64; 2],
    /// The bearing at the start of the element, in radians clockwise from north.
    pub bearing_in: f64,
    /// The bearing at the end of the element, in radians clockwise from north.
    pub bearing_out: f64,
    /// The length of the element, in metres.
    pub length: f64,
    /// The distance along the alignment to the start of the element.
    pub along_start: f64,
    /// The distance along the alignment to the end of the element.
    pub along_end: f64,
    /// The chainage at the start of the element.
    pub chainage_start: f64,
    /// The chainage at the end of the element.
    pub chainage_end: f64,
}

impl Element {
    /// The radius of the element, if it has one.
    pub fn radius(&self) -> Option<f64> {
        match self.kind {
            ElementKind::Straight => None,
            ElementKind::Arc(arc) => Some(arc.radius),
            ElementKind::Spiral(spiral) => Some(spiral.radius),
            ElementKind::Unread(_) => None,
        }
    }

    /// Which way the element turns.
    pub fn side(&self) -> Side {
        match self.kind {
            ElementKind::Straight => Side::None,
            ElementKind::Arc(arc) => Side::of_turn(arc.turn),
            ElementKind::Spiral(spiral) => Side::of_turn(spiral.turn),
            ElementKind::Unread(_) => Side::None,
        }
    }
}

/// What the alignment does at an inner vertex.
#[derive(Clone, Debug, PartialEq)]
pub struct CornerInfo {
    /// The kind of corner.
    pub kind: CornerKind,
    /// The vertex, east and north.
    pub vertex: [f64; 2],
    /// The distance along the alignment to the vertex.
    pub along: f64,
    /// The deflection at the vertex in radians, positive to the left.
    pub deflection: f64,
    /// Which way the alignment turns.
    pub side: Side,
    /// The tangent length on the incoming side, if the corner has one.
    pub tangent_in: Option<f64>,
    /// The tangent length on the outgoing side, if the corner has one.
    pub tangent_out: Option<f64>,
    /// The shift of the curve from the tangent, if the corner has one.
    pub shift: Option<f64>,
    /// The radius of the curve at the corner, if it has one.
    pub radius: Option<f64>,
    /// The length of the arc at the corner, if it has one.
    pub arc_length: Option<f64>,
    /// The spiral at the corner, if it has one.
    pub spiral: Option<SpiralData>,
    /// The elements that make up the curve at the corner.
    pub curve_elements: Vec<usize>,
}

/// A point of the alignment a surveyor needs to set out.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPoint {
    /// The name of the point, such as TS or SC.
    pub name: String,
    /// What the point is, in words.
    pub description: String,
    /// The distance along the alignment to the point.
    pub along: f64,
    /// The chainage the surveyor reads at the point.
    pub chainage: f64,
    /// The east of the point.
    pub easting: f64,
    /// The north of the point.
    pub northing: f64,
}

/// The horizontal geometry of an alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Horizontal {
    /// The elements of the alignment, in order.
    pub elements: Vec<Element>,
    /// What happens at each inner vertex.
    pub corners: Vec<CornerInfo>,
    /// The points a surveyor needs.
    pub key_points: Vec<KeyPoint>,
    /// The chainage of every point along the alignment.
    pub chainages: Chainages,
    /// The length of the alignment.
    pub length: f64,
    /// The east and north of the start of the alignment.
    pub start: [f64; 2],
    /// The east and north of the end of the alignment.
    pub end: [f64; 2],
    /// Where each piece meets the next: empty when the alignment was built
    /// from vertices, where they meet by construction.
    pub joins: Vec<Join>,
}

/// Where one piece of an alignment meets the next, and how well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Join {
    /// The distance along the alignment to the join.
    pub along: f64,
    /// The chainage the surveyor reads there.
    pub chainage: f64,
    /// The element before the join; the one after is the next.
    pub element: usize,
    /// How far the end of the one stands from the start of the next.
    pub position: f64,
    /// The change of direction across the join, in radians, positive to the left.
    pub direction: f64,
}

/// A piece of an alignment as a drawing has it.
#[derive(Clone, Debug, PartialEq)]
pub enum PieceIn {
    /// A straight.
    Straight { start: [f64; 2], end: [f64; 2] },
    /// An arc round `centre`, turning `turn` radians (positive to the left).
    Arc { start: [f64; 2], end: [f64; 2], centre: [f64; 2], radius: f64, turn: f64 },
    /// A transition.
    Transition(Transition),
    /// A part not worked out, of a length along the alignment.
    Unread { start: [f64; 2], end: [f64; 2], length: f64, why: Unread },
}

/// A point on the alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// The east of the point.
    pub easting: f64,
    /// The north of the point.
    pub northing: f64,
    /// The bearing of the alignment at the point, in radians clockwise from north.
    pub bearing: f64,
    /// The radius of the curve the point lies on, if there is one.
    pub radius: Option<f64>,
    /// The chainage the surveyor reads at the point.
    pub chainage: f64,
    /// The distance along the alignment to the point.
    pub along: f64,
    /// The offset of the point from the centre line, positive to the right.
    pub offset: f64,
    /// The element the point lies on.
    pub element: usize,
    /// Other places with the same chainage, if the chainage reads twice.
    pub alternatives: Vec<Point>,
}

/// Which end of the alignment a point falls past.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beyond {
    /// The point is before the start of the alignment.
    Start,
    /// The point is past the end of the alignment.
    End,
}

/// Another place that fits a point nearly as well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InverseAlternative {
    /// The chainage at the place.
    pub chainage: f64,
    /// The distance along the alignment to the place.
    pub along: f64,
    /// The offset of the place from the centre line, positive to the right.
    pub offset: f64,
    /// The distance from the point to the place.
    pub distance: f64,
    /// The element the place lies on.
    pub element: usize,
}

/// The answer to "what chainage and offset is this point at".
#[derive(Clone, Debug, PartialEq)]
pub struct Inverse {
    /// The chainage the surveyor reads.
    pub chainage: f64,
    /// The distance along the alignment to the point.
    pub along: f64,
    /// The offset from the centre line, positive to the right.
    pub offset: f64,
    /// The distance from the point to the alignment.
    pub distance: f64,
    /// The element the point lies on.
    pub element: usize,
    /// Set when the point falls off the end of the alignment.
    pub beyond: Option<Beyond>,
    /// True when more than one place on the alignment fits the point.
    pub ambiguous: bool,
    /// Other places that fit the point nearly as well.
    pub alternatives: Vec<InverseAlternative>,
}

/// What can go wrong with an alignment.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// An alignment needs at least two vertices.
    TooFewVertices,
    /// The number of corners does not match the number of inner vertices.
    CornerCount {
        /// The corners given.
        corners: usize,
        /// The vertices given.
        vertices: usize,
    },
    /// Three points do not lie on a circle.
    NotACircle,
    /// A radius is not a positive number.
    BadRadius(f64),
    /// Two vertices are at the same place.
    ZeroLength,
    /// A number in the alignment is not a real number.
    NotFinite,
    /// The spirals are longer than the corner allows.
    SpiralTooLong,
    /// The place is on a part of the alignment that is not worked out.
    Unread {
        /// The distance along the alignment asked for.
        along: f64,
    },
    /// The chainage is not on the alignment.
    ChainageOff {
        /// The chainage asked for.
        chainage: f64,
    },
    /// The distance along the alignment is not on the alignment.
    AlongOff {
        /// The distance along the alignment asked for.
        along: f64,
        /// The length of the alignment.
        length: f64,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::TooFewVertices => write!(f, "the alignment needs at least two vertices"),
            Error::CornerCount { corners, vertices } => write!(
                f,
                "{corners} corners for {vertices} vertices: one corner for each inner vertex"
            ),
            Error::NotACircle => write!(f, "the three points do not lie on a circle"),
            Error::BadRadius(radius) => write!(f, "the radius {radius} is not a positive number"),
            Error::ZeroLength => write!(f, "two vertices are at the same place"),
            Error::NotFinite => write!(f, "a number in the alignment is not a real number"),
            Error::SpiralTooLong => write!(f, "the spirals are longer than the corner allows"),
            Error::Unread { along } => write!(f, "distance {along} along is on a part of the alignment that is not read"),
            Error::ChainageOff { chainage } => write!(f, "chainage {chainage} is not on the alignment"),
            Error::AlongOff { along, length } => {
                write!(f, "distance {along} along is off the alignment of length {length}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// The unit vector of a maths heading (counter-clockwise from east).
fn unit(heading: f64) -> (f64, f64) {
    (heading.cos(), heading.sin())
}

/// The normal to the left of a maths heading.
fn left_normal(heading: f64) -> (f64, f64) {
    (-heading.sin(), heading.cos())
}

/// The normal to the right of a maths heading.
fn right_normal(heading: f64) -> (f64, f64) {
    (heading.sin(), -heading.cos())
}

/// True when both numbers of a point are real numbers.
fn is_finite(point: [f64; 2]) -> bool {
    point[0].is_finite() && point[1].is_finite()
}

/// The maths heading from one point to another.
fn heading_between(from: [f64; 2], to: [f64; 2]) -> Result<f64, Error> {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    if dx == 0.0 && dy == 0.0 {
        return Err(Error::ZeroLength);
    }
    Ok(dy.atan2(dx))
}

/// The tangent heading of a point on an arc.
fn arc_heading(angle: f64, turn: f64) -> f64 {
    if turn >= 0.0 {
        angle + FRAC_PI_2
    } else {
        angle - FRAC_PI_2
    }
}

/// A straight element between two points.
fn straight_element(start: [f64; 2], end: [f64; 2], along_start: f64) -> Result<Element, Error> {
    if !is_finite(start) || !is_finite(end) {
        return Err(Error::NotFinite);
    }
    let heading = heading_between(start, end)?;
    let length = ((end[0] - start[0]).powi(2) + (end[1] - start[1]).powi(2)).sqrt();
    let bearing = bearing_of_heading(heading);
    Ok(Element {
        kind: ElementKind::Straight,
        start,
        end,
        bearing_in: bearing,
        bearing_out: bearing,
        length,
        along_start,
        along_end: along_start + length,
        chainage_start: 0.0,
        chainage_end: 0.0,
    })
}

/// An arc element.
fn arc_element(start: [f64; 2], end: [f64; 2], arc: ArcData, along_start: f64) -> Element {
    let length = arc.radius * arc.turn.abs();
    Element {
        kind: ElementKind::Arc(arc),
        start,
        end,
        bearing_in: bearing_of_heading(arc_heading(arc.start_angle, arc.turn)),
        bearing_out: bearing_of_heading(arc_heading(arc.start_angle + arc.turn, arc.turn)),
        length,
        along_start,
        along_end: along_start + length,
        chainage_start: 0.0,
        chainage_end: 0.0,
    }
}

/// A spiral element.
fn spiral_element(
    start: [f64; 2],
    end: [f64; 2],
    spiral: SpiralData,
    bearing_in: f64,
    bearing_out: f64,
    along_start: f64,
) -> Element {
    let spiral = SpiralData { transition: spiral.transition.placed(start, heading_of_bearing(bearing_in)), ..spiral };
    Element {
        kind: ElementKind::Spiral(spiral),
        start,
        end,
        bearing_in,
        bearing_out,
        length: spiral.length,
        along_start,
        along_end: along_start + spiral.length,
        chainage_start: 0.0,
        chainage_end: 0.0,
    }
}

/// Shortens an element at its end, by moving the end back along the tangent.
fn shorten(element: &Element, by: f64) -> Element {
    let mut shorter = element.clone();
    shorter.length = element.length - by;
    shorter.along_end = element.along_end - by;
    match element.kind {
        ElementKind::Arc(arc) => {
            let turn = arc.turn - by * arc.turn.signum() / arc.radius;
            let angle = arc.start_angle + turn;
            shorter.end = [
                arc.centre[0] + arc.radius * angle.cos(),
                arc.centre[1] + arc.radius * angle.sin(),
            ];
            shorter.kind = ElementKind::Arc(ArcData { turn, ..arc });
        }
        _ => {
            let heading = heading_of_bearing(element.bearing_out);
            let (ux, uy) = unit(heading);
            shorter.end = [element.end[0] - by * ux, element.end[1] - by * uy];
        }
    }
    shorter
}

/// The arc through three points: from the first to the last, passing the middle.
fn three_point_arc(
    start: [f64; 2],
    mid: [f64; 2],
    end: [f64; 2],
) -> Result<(ArcData, f64), Error> {
    if !is_finite(start) || !is_finite(mid) || !is_finite(end) {
        return Err(Error::NotFinite);
    }
    // The points are measured from the first one, so that the squares in the
    // working are small and nothing is lost when the coordinates are large.
    let bx = mid[0] - start[0];
    let by = mid[1] - start[1];
    let cx = end[0] - start[0];
    let cy = end[1] - start[1];
    let d = 2.0 * (bx * cy - cx * by);
    if d.abs() < 1e-9 {
        return Err(Error::NotACircle);
    }
    let mid_sq = bx * bx + by * by;
    let end_sq = cx * cx + cy * cy;
    let centre = [
        start[0] + (mid_sq * cy - end_sq * by) / d,
        start[1] + (end_sq * bx - mid_sq * cx) / d,
    ];
    let radius = ((start[0] - centre[0]).powi(2) + (start[1] - centre[1]).powi(2)).sqrt();
    if radius < 1e-9 {
        return Err(Error::NotACircle);
    }
    let start_angle = (start[1] - centre[1]).atan2(start[0] - centre[0]);
    let mid_angle = (mid[1] - centre[1]).atan2(mid[0] - centre[0]);
    let end_angle = (end[1] - centre[1]).atan2(end[0] - centre[0]);
    let counter_clockwise = wrap(end_angle - start_angle);
    let turn = if wrap(mid_angle - start_angle) <= counter_clockwise {
        counter_clockwise
    } else {
        counter_clockwise - std::f64::consts::TAU
    };
    let arc = ArcData {
        centre,
        radius,
        turn,
        start_angle,
    };
    let end_heading = arc_heading(start_angle + turn, turn);
    Ok((arc, end_heading))
}

/// The geometry of a spiral-arc-spiral at a corner.
struct SpiralCorner {
    sign: f64,
    a_squared_in: f64,
    a_squared_out: f64,
    turn_in: f64,
    turn_arc: f64,
    turn_out: f64,
    start: [f64; 2],
    arc_start: [f64; 2],
    arc_end: [f64; 2],
    end: [f64; 2],
    centre: [f64; 2],
    start_angle: f64,
    tangent_in: f64,
    tangent_out: f64,
    shift: f64,
}

/// Works out the spiral-arc-spiral that fits a corner.
///
/// The spiral is built on the tangents, so the arc turns by whatever is left
/// of the deflection once the two spirals have had their turn. The distance
/// from the vertex back to the start of the first spiral is then the one that
/// puts the end of the second spiral on the outgoing tangent.
fn spiral_corner(
    vertex: [f64; 2],
    heading_in: f64,
    heading_out: f64,
    spiral_in_length: f64,
    radius: f64,
    spiral_out_length: f64,
) -> Result<SpiralCorner, Error> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(Error::BadRadius(radius));
    }
    let deflection = wrap_signed(heading_out - heading_in);
    if deflection.abs() < 1e-12 {
        return Err(Error::ZeroLength);
    }
    let sign = if deflection > 0.0 { 1.0 } else { -1.0 };
    let a_squared_in = radius * spiral_in_length;
    let a_squared_out = radius * spiral_out_length;
    let turn_in = if spiral_in_length > 0.0 {
        spiral_turn(a_squared_in, spiral_in_length)
    } else {
        0.0
    };
    let turn_out = if spiral_out_length > 0.0 {
        spiral_turn(a_squared_out, spiral_out_length)
    } else {
        0.0
    };
    let turn_arc = deflection.abs() - turn_in - turn_out;
    if turn_arc <= 0.0 {
        return Err(Error::SpiralTooLong);
    }
    // The spiral at the start, built from the vertex.
    let (dx_in, dy_in) = spiral_in_delta(heading_in, a_squared_in, spiral_in_length, sign);
    let arc_start = [vertex[0] + dx_in, vertex[1] + dy_in];
    let heading_arc = heading_in + sign * turn_in;
    let normal = if sign > 0.0 {
        left_normal(heading_arc)
    } else {
        right_normal(heading_arc)
    };
    let centre = [
        arc_start[0] + radius * normal.0,
        arc_start[1] + radius * normal.1,
    ];
    let start_angle = (arc_start[1] - centre[1]).atan2(arc_start[0] - centre[0]);
    let end_angle = start_angle + sign * turn_arc;
    let arc_end = [
        centre[0] + radius * end_angle.cos(),
        centre[1] + radius * end_angle.sin(),
    ];
    let heading_arc_end = heading_arc + sign * turn_arc;
    let (dx_out, dy_out) = spiral_out_delta(heading_arc_end, a_squared_out, spiral_out_length, sign);
    let end = [arc_end[0] + dx_out, arc_end[1] + dy_out];
    // Move the whole curve back along the incoming tangent so that the end
    // of the second spiral lands on the outgoing tangent.
    let (ux, uy) = unit(heading_in);
    let (vx, vy) = unit(heading_out);
    let numerator = (end[0] - vertex[0]) * vy - (end[1] - vertex[1]) * vx;
    let denominator = ux * vy - uy * vx;
    if denominator.abs() < 1e-12 {
        return Err(Error::ZeroLength);
    }
    let tangent_in = numerator / denominator;
    let shift_vector = [-tangent_in * ux, -tangent_in * uy];
    let start = [vertex[0] + shift_vector[0], vertex[1] + shift_vector[1]];
    let arc_start = [arc_start[0] + shift_vector[0], arc_start[1] + shift_vector[1]];
    let arc_end = [arc_end[0] + shift_vector[0], arc_end[1] + shift_vector[1]];
    let end = [end[0] + shift_vector[0], end[1] + shift_vector[1]];
    let centre = [centre[0] + shift_vector[0], centre[1] + shift_vector[1]];
    // The shift is how far the curve sits off the tangent.
    let across = (centre[0] - vertex[0]) * uy - (centre[1] - vertex[1]) * ux;
    let shift = (across.abs() - radius).abs();
    // The distance from the vertex to the end of the second spiral.
    let tangent_out = (end[0] - vertex[0]) * vx + (end[1] - vertex[1]) * vy;
    Ok(SpiralCorner {
        sign,
        a_squared_in,
        a_squared_out,
        turn_in,
        turn_arc,
        turn_out,
        start,
        arc_start,
        arc_end,
        end,
        centre,
        start_angle,
        tangent_in,
        tangent_out,
        shift,
    })
}

/// A corner being turned: its vertex, the vertex after it and the headings
/// into and out of it.
struct Turning {
    vertex: [f64; 2],
    next_vertex: [f64; 2],
    heading_in: f64,
    heading_out: f64,
}

impl Turning {
    /// Rounds the corner by an arc: the straight or arc `pending` runs up to
    /// it, and the straight out of it is returned.
    fn arc(&self, pending: &Element, radius: f64, elements: &mut Vec<Element>, corners: &mut Vec<CornerInfo>) -> Result<Element, Error> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::BadRadius(radius));
        }
        let deflection = wrap_signed(self.heading_out - self.heading_in);
        let tangent = radius * (deflection.abs() / 2.0).tan();
        let shortened = shorten(pending, tangent);
        let start = shortened.end;
        let (vx, vy) = unit(self.heading_out);
        let end = [self.vertex[0] + tangent * vx, self.vertex[1] + tangent * vy];
        let normal = if deflection > 0.0 {
            left_normal(self.heading_in)
        } else {
            right_normal(self.heading_in)
        };
        let centre = [
            start[0] + radius * normal.0,
            start[1] + radius * normal.1,
        ];
        let start_angle = (start[1] - centre[1]).atan2(start[0] - centre[0]);
        let arc = ArcData {
            centre,
            radius,
            turn: deflection,
            start_angle,
        };
        elements.push(shortened);
        let along = elements[elements.len() - 1].along_end;
        let arc_element = arc_element(start, end, arc, along);
        let arc_index = elements.len();
        elements.push(arc_element);
        let along = elements[elements.len() - 1].along_end;
        corners.push(CornerInfo {
            kind: CornerKind::Arc,
            vertex: self.vertex,
            along,
            deflection,
            side: Side::of_turn(deflection),
            tangent_in: Some(tangent),
            tangent_out: Some(tangent),
            shift: Some(0.0),
            radius: Some(radius),
            arc_length: Some(radius * deflection.abs()),
            spiral: None,
            curve_elements: vec![arc_index],
        });
        straight_element(end, self.next_vertex, along)
    }

    /// Rounds the corner by an arc between spirals of the lengths given (0:
    /// none), as [`arc`](Self::arc) does.
    fn spiral(
        &self,
        pending: &Element,
        [spiral_in_length, spiral_out_length]: [f64; 2],
        radius: f64,
        elements: &mut Vec<Element>,
        corners: &mut Vec<CornerInfo>,
    ) -> Result<Element, Error> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::BadRadius(radius));
        }
        if spiral_in_length < 0.0 || spiral_out_length < 0.0 {
            return Err(Error::BadRadius(radius));
        }
        let deflection = wrap_signed(self.heading_out - self.heading_in);
        let corner = spiral_corner(
            self.vertex,
            self.heading_in,
            self.heading_out,
            spiral_in_length,
            radius,
            spiral_out_length,
        )?;
        let sign = corner.sign;
        let mut curve_elements: Vec<usize> = Vec::new();
        let mut spiral = None;
        // The straight up to the start of the spiral.
        let shortened = shorten(pending, corner.tangent_in);
        elements.push(shortened);
        let along = elements[elements.len() - 1].along_end;
        if spiral_in_length > 0.0 {
            let spiral_in = clothoid(corner.a_squared_in.sqrt(), radius, spiral_in_length, sign * corner.turn_in, true)?;
            spiral = Some(spiral_in);
            let bearing_in = bearing_of_heading(self.heading_in);
            let bearing_out = bearing_of_heading(self.heading_in + sign * corner.turn_in);
            let element = spiral_element(
                corner.start,
                corner.arc_start,
                spiral_in,
                bearing_in,
                bearing_out,
                along,
            );
            curve_elements.push(elements.len());
            elements.push(element);
        }
        let along = elements[elements.len() - 1].along_end;
        let arc = ArcData {
            centre: corner.centre,
            radius,
            turn: sign * corner.turn_arc,
            start_angle: corner.start_angle,
        };
        let arc_element = arc_element(corner.arc_start, corner.arc_end, arc, along);
        curve_elements.push(elements.len());
        elements.push(arc_element);
        let along = elements[elements.len() - 1].along_end;
        if spiral_out_length > 0.0 {
            let spiral = clothoid(corner.a_squared_out.sqrt(), radius, spiral_out_length, sign * corner.turn_out, false)?;
            let heading_arc_end = self.heading_in + sign * (corner.turn_in + corner.turn_arc);
            let bearing_in = bearing_of_heading(heading_arc_end);
            let bearing_out = bearing_of_heading(self.heading_out);
            let element = spiral_element(
                corner.arc_end,
                corner.end,
                spiral,
                bearing_in,
                bearing_out,
                along,
            );
            curve_elements.push(elements.len());
            elements.push(element);
        }
        let along = elements[elements.len() - 1].along_end;
        corners.push(CornerInfo {
            kind: CornerKind::Spiral,
            vertex: self.vertex,
            along,
            deflection,
            side: Side::of_turn(deflection),
            tangent_in: Some(corner.tangent_in),
            tangent_out: Some(corner.tangent_out),
            shift: Some(corner.shift),
            radius: Some(radius),
            arc_length: Some(radius * corner.turn_arc.abs()),
            spiral,
            curve_elements,
        });
        straight_element(corner.end, self.next_vertex, along)
    }
}

/// Builds the horizontal geometry of an alignment.
pub fn build(alignment: &Alignment) -> Result<Horizontal, Error> {
    let vertices = &alignment.vertices;
    if vertices.len() < 2 {
        return Err(Error::TooFewVertices);
    }
    if alignment.corners.len() + 2 != vertices.len() {
        return Err(Error::CornerCount {
            corners: alignment.corners.len(),
            vertices: vertices.len(),
        });
    }
    let mut elements: Vec<Element> = Vec::new();
    let mut corners: Vec<CornerInfo> = Vec::new();

    // The first segment runs from the first vertex to the second.
    let mut pending: Element = match alignment.first_arc {
        Some(mid) => {
            let (arc, _) = three_point_arc(vertices[0], mid, vertices[1])?;
            arc_element(vertices[0], vertices[1], arc, 0.0)
        }
        None => straight_element(vertices[0], vertices[1], 0.0)?,
    };

    for index in 1..vertices.len() - 1 {
        let vertex = vertices[index];
        let next_vertex = vertices[index + 1];
        let heading_out = heading_between(vertex, next_vertex)?;
        let heading_in = heading_of_bearing(pending.bearing_out);
        let turning = Turning { vertex, next_vertex, heading_in, heading_out };
        match alignment.corners[index - 1] {
            Corner::Sharp => {
                let deflection = wrap_signed(heading_out - heading_in);
                elements.push(pending);
                let along = elements[elements.len() - 1].along_end;
                corners.push(CornerInfo {
                    kind: CornerKind::Sharp,
                    vertex,
                    along,
                    deflection,
                    side: Side::of_turn(deflection),
                    tangent_in: None,
                    tangent_out: None,
                    shift: None,
                    radius: None,
                    arc_length: None,
                    spiral: None,
                    curve_elements: Vec::new(),
                });
                pending = straight_element(vertex, next_vertex, along)?;
            }
            Corner::Arc(radius) => {
                pending = turning.arc(&pending, radius, &mut elements, &mut corners)?;
            }
            Corner::Spiral {
                spiral_in: spiral_in_length,
                radius,
                spiral_out: spiral_out_length,
            } => {
                let lengths = [spiral_in_length, spiral_out_length];
                pending = turning.spiral(&pending, lengths, radius, &mut elements, &mut corners)?;
            }
            Corner::ArcToNext { mid } => {
                let (arc, heading_arc) = three_point_arc(vertex, mid, next_vertex)?;
                let deflection = wrap_signed(heading_arc - heading_in);
                elements.push(pending);
                let along = elements[elements.len() - 1].along_end;
                corners.push(CornerInfo {
                    kind: CornerKind::ArcToNext,
                    vertex,
                    along,
                    deflection,
                    side: Side::of_turn(deflection),
                    tangent_in: None,
                    tangent_out: None,
                    shift: None,
                    radius: Some(arc.radius),
                    arc_length: Some(arc.radius * arc.turn.abs()),
                    spiral: None,
                    curve_elements: Vec::new(),
                });
                pending = arc_element(vertex, next_vertex, arc, along);
            }
        }
    }
    elements.push(pending);

    let chainages = Chainages::from_alignment(alignment);
    for element in &mut elements {
        element.chainage_start = chainages.chainage_at(element.along_start);
        element.chainage_end = chainages.chainage_at(element.along_end);
    }
    let length = elements[elements.len() - 1].along_end;
    let start = elements[0].start;
    let end = elements[elements.len() - 1].end;
    let key_points = key_points(&elements, &corners, &chainages);
    Ok(Horizontal {
        elements,
        corners,
        key_points,
        chainages,
        length,
        start,
        end,
        joins: Vec::new(),
    })
}

/// Builds the horizontal geometry from the pieces a drawing has, in their
/// order: any straights, arcs, transitions and parts not read, in any
/// order. Each piece keeps its own start; where it meets the one before is
/// measured and kept in [`Horizontal::joins`].
pub fn from_pieces(pieces: &[PieceIn], chainages: Chainages) -> Result<Horizontal, Error> {
    if pieces.is_empty() {
        return Err(Error::TooFewVertices);
    }
    let mut elements: Vec<Element> = Vec::with_capacity(pieces.len());
    let mut along = 0.0;
    for piece in pieces {
        let element = match piece {
            PieceIn::Straight { start, end } => straight_element(*start, *end, along)?,
            PieceIn::Arc { start, end, centre, radius, turn } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(Error::BadRadius(*radius));
                }
                // The arc ends where its turn takes it, so a drawn end
                // that is not on it shows at the join.
                let _ = end;
                let start_angle = (start[1] - centre[1]).atan2(start[0] - centre[0]);
                let end_angle = start_angle + turn;
                let end = [centre[0] + radius * end_angle.cos(), centre[1] + radius * end_angle.sin()];
                arc_element(*start, end, ArcData { centre: *centre, radius: *radius, turn: *turn, start_angle }, along)
            }
            PieceIn::Transition(t) => {
                let tighter = t.k_start.abs().max(t.k_end.abs());
                let data = SpiralData {
                    parameter_a: t.parameter_a().unwrap_or(f64::NAN),
                    radius: 1.0 / tighter,
                    length: t.arc_length(),
                    turn: t.turn(),
                    spiral_in: t.k_end.abs() > t.k_start.abs(),
                    shape: t.shape,
                    transition: *t,
                };
                let end = t.end();
                spiral_element(t.start, end.point, data, bearing_of_heading(t.heading), bearing_of_heading(end.heading), along)
            }
            PieceIn::Unread { start, end, length, why } => Element {
                kind: ElementKind::Unread(*why),
                start: *start,
                end: *end,
                bearing_in: f64::NAN,
                bearing_out: f64::NAN,
                length: *length,
                along_start: along,
                along_end: along + length,
                chainage_start: 0.0,
                chainage_end: 0.0,
            },
        };
        along = element.along_end;
        elements.push(element);
    }
    for element in &mut elements {
        element.chainage_start = chainages.chainage_at(element.along_start);
        element.chainage_end = chainages.chainage_at(element.along_end);
    }
    let mut joins = Vec::new();
    for (i, pair) in elements.windows(2).enumerate() {
        let (a, b) = (&pair[0], &pair[1]);
        if matches!(a.kind, ElementKind::Unread(_)) || matches!(b.kind, ElementKind::Unread(_)) {
            continue;
        }
        joins.push(Join {
            along: a.along_end,
            chainage: chainages.chainage_at(a.along_end),
            element: i,
            position: (a.end[0] - b.start[0]).hypot(a.end[1] - b.start[1]),
            direction: wrap_signed(heading_of_bearing(b.bearing_in) - heading_of_bearing(a.bearing_out)),
        });
    }
    let mut key_points = key_points(&elements, &[], &chainages);
    for (i, pair) in elements.windows(2).enumerate() {
        let (name, description) = join_name(&pair[0], &pair[1]);
        let join = &elements[i];
        let at = if matches!(pair[0].kind, ElementKind::Unread(_)) { pair[1].start } else { join.end };
        key_points.push(KeyPoint {
            name: name.to_string(),
            description: description.to_string(),
            along: join.along_end,
            chainage: chainages.chainage_at(join.along_end),
            easting: at[0],
            northing: at[1],
        });
    }
    key_points.sort_by(|a, b| a.along.partial_cmp(&b.along).unwrap_or(std::cmp::Ordering::Equal));
    let length = elements[elements.len() - 1].along_end;
    let start = elements[0].start;
    let end = elements[elements.len() - 1].end;
    Ok(Horizontal { elements, corners: Vec::new(), key_points, chainages, length, start, end, joins })
}

/// The name of the point where one element meets the next, and what it is.
fn join_name(a: &Element, b: &Element) -> (&'static str, &'static str) {
    use ElementKind::{Arc, Spiral, Straight, Unread as NotRead};
    match (&a.kind, &b.kind) {
        (NotRead(_), _) => ("UR", "end of a part not read"),
        (_, NotRead(_)) => ("UR", "start of a part not read"),
        (Straight, Straight) => ("IP", "intersection point, the straights meet here"),
        (Straight, Arc(_)) => ("TP", "tangent point, straight to curve"),
        (Arc(_), Straight) => ("TP", "tangent point, curve to straight"),
        (Straight, Spiral(_)) => ("TS", "tangent to spiral"),
        (Spiral(_), Straight) => ("ST", "spiral to tangent"),
        (Spiral(_), Arc(_)) => ("SC", "spiral to curve"),
        (Arc(_), Spiral(_)) => ("CS", "curve to spiral"),
        (Spiral(_), Spiral(_)) => ("SS", "spiral to spiral"),
        (Arc(x), Arc(y)) if x.turn.signum() == y.turn.signum() => ("PCC", "compound curve, one radius to the next"),
        (Arc(_), Arc(_)) => ("PRC", "reverse curve, the turn changes side"),
    }
}

/// The points a surveyor needs: the ends, the tangent and spiral points, and
/// the point where each arc is furthest from its chord.
fn key_points(elements: &[Element], corners: &[CornerInfo], chainages: &Chainages) -> Vec<KeyPoint> {
    let mut points: Vec<KeyPoint> = Vec::new();
    let mut push = |name: &str, description: &str, along: f64, easting: f64, northing: f64| {
        points.push(KeyPoint {
            name: name.to_string(),
            description: description.to_string(),
            along,
            chainage: chainages.chainage_at(along),
            easting,
            northing,
        });
    };
    push(
        "BOA",
        "beginning of the alignment",
        elements[0].along_start,
        elements[0].start[0],
        elements[0].start[1],
    );
    let last = &elements[elements.len() - 1];
    push(
        "EOA",
        "end of the alignment",
        last.along_end,
        last.end[0],
        last.end[1],
    );
    for corner in corners {
        match corner.kind {
            CornerKind::Sharp => {
                push(
                    "IP",
                    "intersection point, the straights meet here",
                    corner.along,
                    corner.vertex[0],
                    corner.vertex[1],
                );
            }
            CornerKind::Arc => {
                let element = &elements[corner.curve_elements[0]];
                push(
                    "TP",
                    "tangent point, straight to curve",
                    element.along_start,
                    element.start[0],
                    element.start[1],
                );
                push(
                    "TP",
                    "tangent point, curve to straight",
                    element.along_end,
                    element.end[0],
                    element.end[1],
                );
            }
            CornerKind::Spiral => {
                let first = &elements[corner.curve_elements[0]];
                push(
                    "TS",
                    "tangent to spiral",
                    first.along_start,
                    first.start[0],
                    first.start[1],
                );
                let arc = &elements[corner.curve_elements[corner.curve_elements.len() - 2]];
                push(
                    "SC",
                    "spiral to curve",
                    arc.along_start,
                    arc.start[0],
                    arc.start[1],
                );
                push(
                    "CS",
                    "curve to spiral",
                    arc.along_end,
                    arc.end[0],
                    arc.end[1],
                );
                if corner.curve_elements.len() > 2 {
                    let last_spiral = &elements[corner.curve_elements[2]];
                    push(
                        "ST",
                        "spiral to tangent",
                        last_spiral.along_end,
                        last_spiral.end[0],
                        last_spiral.end[1],
                    );
                }
            }
            CornerKind::ArcToNext => {
                push(
                    "IP",
                    "intersection point, the straight meets the arc here",
                    corner.along,
                    corner.vertex[0],
                    corner.vertex[1],
                );
            }
        }
    }
    for element in elements {
        if let ElementKind::Arc(arc) = element.kind {
            let angle = arc.start_angle + arc.turn / 2.0;
            let easting = arc.centre[0] + arc.radius * angle.cos();
            let northing = arc.centre[1] + arc.radius * angle.sin();
            push(
                "APEX",
                "the point of the arc furthest from its chord",
                element.along_start + element.length / 2.0,
                easting,
                northing,
            );
        }
    }
    points.sort_by(|a, b| {
        a.along
            .partial_cmp(&b.along)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    points
}

/// A place on the alignment that fits a point.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    along: f64,
    offset: f64,
    distance: f64,
    element: usize,
    /// Set when the place is the end of the element, so the point lies past it.
    clamped: Option<Beyond>,
    /// True when the point is on the centre of a curve, so more than one
    /// place on the alignment fits it.
    ambiguous: bool,
}

impl Horizontal {
    /// The element at a distance along the alignment.
    pub fn element_index_at(&self, along: f64) -> Option<usize> {
        if along < 0.0 || along > self.length {
            return None;
        }
        self.elements
            .iter()
            .position(|e| along >= e.along_start && along <= e.along_end)
    }

    /// The point on the alignment at a chainage and an offset.
    ///
    /// The offset is positive to the right of the direction of travel. When
    /// the chainage reads in two places, the first place along the alignment
    /// is the answer and the other is in `alternatives`.
    pub fn point_at(&self, chainage: f64, offset: f64) -> Result<Point, Error> {
        let alongs = self.chainages.along_of(chainage);
        if alongs.is_empty() {
            return Err(Error::ChainageOff { chainage });
        }
        let mut points: Vec<Point> = Vec::new();
        for along in alongs {
            points.push(self.point_at_along(along, offset)?);
        }
        let mut first = points.remove(0);
        first.alternatives = points;
        Ok(first)
    }

    /// The point on the alignment at a distance along the alignment and an
    /// offset. This is the same as `point_at` but without the equation, so
    /// there is never any doubt which place is meant.
    pub fn point_at_along(&self, along: f64, offset: f64) -> Result<Point, Error> {
        let index = self
            .element_index_at(along)
            .ok_or(Error::AlongOff {
                along,
                length: self.length,
            })?;
        let element = &self.elements[index];
        if let ElementKind::Unread(_) = element.kind {
            return Err(Error::Unread { along });
        }
        let (easting, northing, heading, radius) = element_point(element, along, offset);
        Ok(Point {
            easting,
            northing,
            bearing: bearing_of_heading(heading),
            radius,
            chainage: self.chainages.chainage_at(along),
            along,
            offset,
            element: index,
            alternatives: Vec::new(),
        })
    }

    /// The chainage and offset of a point.
    ///
    /// The answer is the place on the alignment that fits the point best.
    /// When the point lies off the end of the alignment the answer is the end
    /// and `beyond` says which end. When more than one place fits the point
    /// about as well, the others are in `alternatives`.
    pub fn chainage_of(&self, easting: f64, northing: f64) -> Result<Inverse, Error> {
        let mut candidates: Vec<Candidate> = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            candidates.extend(element_candidates(element, index, easting, northing));
        }
        if candidates.is_empty() {
            return Err(Error::TooFewVertices);
        }
        candidates.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let best = candidates[0];
        // Two places that fit the point to within a millimetre of each other
        // are both worth saying so, unless they are the same place.
        let tolerance = 1e-3;
        let alternatives: Vec<InverseAlternative> = candidates
            .iter()
            .skip(1)
            .filter(|c| {
                c.distance - best.distance <= tolerance && (c.along - best.along).abs() > 1e-6
            })
            .map(|c| InverseAlternative {
                chainage: self.chainages.chainage_at(c.along),
                along: c.along,
                offset: c.offset,
                distance: c.distance,
                element: c.element,
            })
            .collect();
        let last_element = self.elements.len() - 1;
        let beyond = match best.clamped {
            Some(Beyond::Start) if best.element == 0 => Some(Beyond::Start),
            Some(Beyond::End) if best.element == last_element => Some(Beyond::End),
            _ => None,
        };
        Ok(Inverse {
            chainage: self.chainages.chainage_at(best.along),
            along: best.along,
            offset: best.offset,
            distance: best.distance,
            element: best.element,
            beyond,
            ambiguous: best.ambiguous || !alternatives.is_empty(),
            alternatives,
        })
    }
}

/// The point on an element at a distance along the alignment, with an offset.
fn element_point(element: &Element, along: f64, offset: f64) -> (f64, f64, f64, Option<f64>) {
    let distance = along - element.along_start;
    match element.kind {
        ElementKind::Straight => {
            let heading = heading_of_bearing(element.bearing_in);
            let (ux, uy) = unit(heading);
            let easting = element.start[0] + distance * ux;
            let northing = element.start[1] + distance * uy;
            let (rx, ry) = right_normal(heading);
            (
                easting + offset * rx,
                northing + offset * ry,
                heading,
                None,
            )
        }
        ElementKind::Arc(arc) => {
            let angle = arc.start_angle + arc.turn.signum() * distance / arc.radius;
            let radial = if arc.turn >= 0.0 {
                arc.radius + offset
            } else {
                arc.radius - offset
            };
            let easting = arc.centre[0] + radial * angle.cos();
            let northing = arc.centre[1] + radial * angle.sin();
            let mut heading = arc_heading(angle, arc.turn);
            if radial < 0.0 {
                heading += std::f64::consts::PI;
            }
            (easting, northing, heading, Some(radial.abs()))
        }
        ElementKind::Spiral(spiral) => {
            let place = spiral.transition.at(distance);
            let (rx, ry) = right_normal(place.heading);
            // The radius of the curve at the point: none where it is straight.
            let local = (place.curvature.abs() > 1e-15).then(|| 1.0 / place.curvature.abs());
            (
                place.point[0] + offset * rx,
                place.point[1] + offset * ry,
                place.heading,
                local,
            )
        }
        ElementKind::Unread(_) => (f64::NAN, f64::NAN, f64::NAN, None),
    }
}

/// The point on a spiral at a distance from its start, and the heading there.
fn spiral_point(_element: &Element, spiral: SpiralData, distance: f64) -> (f64, f64, f64) {
    let place = spiral.transition.at(distance);
    (place.point[0], place.point[1], place.heading)
}

/// The places on an element that fit a point.
fn element_candidates(
    element: &Element,
    index: usize,
    easting: f64,
    northing: f64,
) -> Vec<Candidate> {
    match element.kind {
        ElementKind::Straight => vec![straight_candidate(element, index, easting, northing)],
        ElementKind::Arc(arc) => vec![arc_candidate(element, index, arc, easting, northing)],
        ElementKind::Spiral(spiral) => {
            spiral_candidates(element, index, spiral, easting, northing)
        }
        ElementKind::Unread(_) => Vec::new(),
    }
}

/// The closest place on a straight to a point.
fn straight_candidate(
    element: &Element,
    index: usize,
    easting: f64,
    northing: f64,
) -> Candidate {
    let heading = heading_of_bearing(element.bearing_in);
    let (ux, uy) = unit(heading);
    let rx = easting - element.start[0];
    let ry = northing - element.start[1];
    let raw = (rx * ux + ry * uy) / element.length;
    let clamped = if raw < 0.0 {
        Some(Beyond::Start)
    } else if raw > 1.0 {
        Some(Beyond::End)
    } else {
        None
    };
    let t = raw.clamp(0.0, 1.0);
    let closest = [
        element.start[0] + t * element.length * ux,
        element.start[1] + t * element.length * uy,
    ];
    let vx = easting - closest[0];
    let vy = northing - closest[1];
    Candidate {
        along: element.along_start + t * element.length,
        offset: -(ux * vy - uy * vx),
        distance: (vx * vx + vy * vy).sqrt(),
        element: index,
        clamped,
        ambiguous: false,
    }
}

/// The closest place on an arc to a point.
fn arc_candidate(
    element: &Element,
    index: usize,
    arc: ArcData,
    easting: f64,
    northing: f64,
) -> Candidate {
    let rx = easting - arc.centre[0];
    let ry = northing - arc.centre[1];
    let radius_here = (rx * rx + ry * ry).sqrt();
    let angle = ry.atan2(rx);
    let sweep = if arc.turn >= 0.0 {
        wrap(angle - arc.start_angle)
    } else {
        -wrap(arc.start_angle - angle)
    };
    let on_arc = if arc.turn >= 0.0 {
        sweep <= arc.turn
    } else {
        sweep >= arc.turn
    };
    let ambiguous = radius_here < 1e-6 * arc.radius;
    if on_arc {
        // The sweep is the turn, which is negative on a right hand arc, but
        // the distance along the alignment always grows.
        let along = element.along_start + sweep.abs() * arc.radius;
        let offset = if arc.turn >= 0.0 {
            radius_here - arc.radius
        } else {
            arc.radius - radius_here
        };
        return Candidate {
            along,
            offset,
            distance: (radius_here - arc.radius).abs(),
            element: index,
            clamped: None,
            ambiguous,
        };
    }
    // The point is off the end of the arc, so the nearest place is an end.
    let to_start = (easting - element.start[0]).powi(2) + (northing - element.start[1]).powi(2);
    let to_end = (easting - element.end[0]).powi(2) + (northing - element.end[1]).powi(2);
    if to_start <= to_end {
        let heading = heading_of_bearing(element.bearing_in);
        let (ux, uy) = unit(heading);
        let vx = easting - element.start[0];
        let vy = northing - element.start[1];
        Candidate {
            along: element.along_start,
            offset: -(ux * vy - uy * vx),
            distance: to_start.sqrt(),
            element: index,
            clamped: Some(Beyond::Start),
            ambiguous,
        }
    } else {
        let heading = heading_of_bearing(element.bearing_out);
        let (ux, uy) = unit(heading);
        let vx = easting - element.end[0];
        let vy = northing - element.end[1];
        Candidate {
            along: element.along_end,
            offset: -(ux * vy - uy * vx),
            distance: to_end.sqrt(),
            element: index,
            clamped: Some(Beyond::End),
            ambiguous,
        }
    }
}

/// The places on a spiral that fit a point.
///
/// The distance from a point to a spiral can have more than one low point, so
/// the spiral is walked in steps, and every low point found is tidied up.
fn spiral_candidates(
    element: &Element,
    index: usize,
    spiral: SpiralData,
    easting: f64,
    northing: f64,
) -> Vec<Candidate> {
    let steps = 32.max((element.length / 2.0).ceil() as usize);
    let mut sampled: Vec<(f64, f64)> = Vec::new();
    for step in 0..=steps {
        let along = element.length * (step as f64) / (steps as f64);
        let (x, y, _) = spiral_point(element, spiral, along);
        let distance = (x - easting).powi(2) + (y - northing).powi(2);
        sampled.push((along, distance.sqrt()));
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for step in 0..sampled.len() {
        let here = sampled[step].1;
        let before = if step == 0 {
            f64::INFINITY
        } else {
            sampled[step - 1].1
        };
        let after = if step + 1 == sampled.len() {
            f64::INFINITY
        } else {
            sampled[step + 1].1
        };
        if here > before || here > after {
            continue;
        }
        let low = if step == 0 {
            0.0
        } else {
            sampled[step - 1].0
        };
        let high = if step + 1 == sampled.len() {
            element.length
        } else {
            sampled[step + 1].0
        };
        let mut measure = |along: f64| {
            let (x, y, _) = spiral_point(element, spiral, along);
            ((x - easting).powi(2) + (y - northing).powi(2)).sqrt()
        };
        let best = refine_minimum(&mut measure, low, high);
        candidates.push(spiral_candidate_at(
            element,
            index,
            spiral,
            best.0,
            easting,
            northing,
        ));
    }
    candidates
}

/// The place on a spiral that fits a point.
fn spiral_candidate_at(
    element: &Element,
    index: usize,
    spiral: SpiralData,
    along: f64,
    easting: f64,
    northing: f64,
) -> Candidate {
    let (x, y, heading) = spiral_point(element, spiral, along);
    let (ux, uy) = unit(heading);
    let vx = easting - x;
    let vy = northing - y;
    let clamped = if along <= 1e-9 {
        Some(Beyond::Start)
    } else if along >= element.length - 1e-9 {
        Some(Beyond::End)
    } else {
        None
    };
    Candidate {
        along: element.along_start + along,
        offset: -(ux * vy - uy * vx),
        distance: (vx * vx + vy * vy).sqrt(),
        element: index,
        clamped,
        ambiguous: false,
    }
}

/// Tidies up a low point of a curve by searching around it.
fn refine_minimum(measure: &mut dyn FnMut(f64) -> f64, low: f64, high: f64) -> (f64, f64) {
    let ratio = (5.0f64.sqrt() - 1.0) / 2.0;
    let mut a = low;
    let mut b = high;
    let mut c = b - ratio * (b - a);
    let mut d = a + ratio * (b - a);
    let mut fc = measure(c);
    let mut fd = measure(d);
    for _ in 0..100 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - ratio * (b - a);
            fc = measure(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + ratio * (b - a);
            fd = measure(d);
        }
        if (b - a).abs() < 1e-10 {
            break;
        }
    }
    let along = (a + b) / 2.0;
    (along, measure(along))
}
