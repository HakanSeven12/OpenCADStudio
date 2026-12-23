//! The review of the spiral-arc-spiral corners.
//!
//! A corner is compared with a path made by adding up the curvature in
//! small steps: the way the corner is laid out on the ground. The position
//! has to be the same to a millimetre and the bearing to a second, at every
//! metre of the corner, for a turn to the left and to the right, for equal
//! and unequal clothoids, and for a small and a large A.

use ocs_survey::alignment_in::{Alignment, Corner};
use super::angle::{bearing_of_heading, heading_of_bearing};
use super::horizontal::{self, ElementKind, Side};
use super::spiral;
use std::f64::consts::{FRAC_PI_2, PI};

/// The easting of the start of the test alignments.
const EAST: f64 = 500000.0;
/// The northing of the start of the test alignments.
const NORTH: f64 = 6900000.0;
/// How far the intersection point of the corner is from the start.
const TO_VERTEX: f64 = 1000.0;
/// How far the vertex after the corner is from the intersection point.
const PAST_VERTEX: f64 = 800.0;
/// How close a position has to be to the walked path: a millimetre.
const POSITION_TOLERANCE: f64 = 0.001;
/// How close a bearing has to be to the walked path: a second.
const BEARING_TOLERANCE: f64 = PI / (180.0 * 3600.0);

/// True when two numbers are the same to within a tolerance.
fn close(first: f64, second: f64, tolerance: f64) -> bool {
    (first - second).abs() <= tolerance
}

/// The path of a corner, made by adding up its curvature in small steps.
///
/// The curvature of a spiral-arc-spiral corner grows from nothing to one
/// over the radius over the first clothoid, stays at that over the arc, and
/// falls back to nothing over the second clothoid. The heading is added up
/// in the same steps, so the path is the one a person setting the corner
/// out on the ground would follow.
struct Path {
    /// The easting and the northing at the end of each step.
    positions: Vec<[f64; 2]>,
    /// The heading at the end of each step, clockwise from north.
    headings: Vec<f64>,
    /// The length of a step.
    step: f64,
    /// The length of the whole corner.
    length: f64,
}

impl Path {
    /// Walks a corner from its tangent to spiral point.
    ///
    /// The deflection is in radians, and `right` says which way the corner
    /// turns.
    fn walk(
        spiral_in: f64,
        radius: f64,
        spiral_out: f64,
        deflection: f64,
        right: bool,
    ) -> Path {
        let turn = if right { 1.0 } else { -1.0 };
        // The arc turns what is left of the deflection once the two
        // clothoids have had their turn.
        let arc = radius * deflection - spiral_in / 2.0 - spiral_out / 2.0;
        let length = spiral_in + arc + spiral_out;
        let steps = (length / 0.001).ceil() as usize;
        let step = length / steps as f64;
        let mut positions = Vec::with_capacity(steps + 1);
        let mut headings = Vec::with_capacity(steps + 1);
        let mut east = 0.0;
        let mut north = 0.0;
        let mut heading = 0.0;
        positions.push([east, north]);
        headings.push(heading);
        for count in 0..steps {
            let along = (count as f64 + 0.5) * step;
            let curvature = if along < spiral_in {
                along / (spiral_in * radius)
            } else if along < spiral_in + arc {
                1.0 / radius
            } else {
                (length - along) / (spiral_out * radius)
            };
            let middle = heading + turn * curvature * step / 2.0;
            east += step * middle.sin();
            north += step * middle.cos();
            heading += turn * curvature * step;
            positions.push([east, north]);
            headings.push(heading);
        }
        Path {
            positions,
            headings,
            step,
            length,
        }
    }

    /// The point at a distance along the corner, and the heading there.
    fn at(&self, along: f64) -> ([f64; 2], f64) {
        let index = ((along / self.step).floor() as usize).min(self.positions.len() - 2);
        let rest = along - index as f64 * self.step;
        let here = self.positions[index];
        let next = self.positions[index + 1];
        let east = here[0] + rest * (next[0] - here[0]) / self.step;
        let north = here[1] + rest * (next[1] - here[1]) / self.step;
        let heading =
            self.headings[index] + rest * (self.headings[index + 1] - self.headings[index]) / self.step;
        ([east, north], heading)
    }

    /// The tangent lengths of the corner: from the intersection point back
    /// to the tangent to spiral point, and on from the intersection point
    /// to the spiral to tangent point.
    fn tangents(&self) -> (f64, f64) {
        let end = self.positions[self.positions.len() - 1];
        let heading = self.headings[self.headings.len() - 1];
        // The intersection of the incoming line with the line through the
        // end of the corner.
        let (dx, dy) = (heading.sin(), heading.cos());
        let to_intersection = -end[0] / dx;
        (end[1] + to_intersection * dy, -to_intersection)
    }
}

/// An alignment with a spiral-arc-spiral corner in the middle of it.
///
/// The corner is at a vertex 1000 m along the first straight, so that the
/// straight is long enough to hold the tangent length of the corner.
fn corner_alignment(
    spiral_in: f64,
    radius: f64,
    spiral_out: f64,
    deflection: f64,
    right: bool,
) -> Alignment {
    let vertex = [EAST, NORTH + TO_VERTEX];
    // The bearing after the corner: north turned by the deflection.
    let bearing = if right { deflection } else { -deflection };
    let heading = FRAC_PI_2 - bearing;
    let next = [
        vertex[0] + PAST_VERTEX * heading.cos(),
        vertex[1] + PAST_VERTEX * heading.sin(),
    ];
    Alignment {
        name: "corner".to_string(),
        start_chainage: 100.0,
        equations: Vec::new(),
        vertices: vec![[EAST, NORTH], vertex, next],
        first_arc: None,
        corners: vec![Corner::Spiral {
            spiral_in,
            radius,
            spiral_out,
        }],
        profiles: Vec::new(),
    }
}

/// Checks a corner against the path made by adding up the curvature.
///
/// The tangent lengths have to be the ones the path gives, and the position
/// and the bearing have to be the same along the whole corner.
fn check_corner(
    spiral_in: f64,
    radius: f64,
    spiral_out: f64,
    deflection: f64,
    right: bool,
) {
    let path = Path::walk(
        spiral_in,
        radius,
        spiral_out,
        deflection.to_radians(),
        right,
    );
    let (tangent_in, tangent_out) = path.tangents();
    let design = corner_alignment(
        spiral_in,
        radius,
        spiral_out,
        deflection.to_radians(),
        right,
    );
    let built = horizontal::build(&design).expect("the corner should build");
    let corner = &built.corners[0];

    // The corner turns the way it was asked to.
    let side = if right { Side::Right } else { Side::Left };
    assert_eq!(corner.side, side);
    assert!(close(
        corner.deflection.abs().to_degrees(),
        deflection,
        1e-9
    ));

    // The tangent lengths are the ones the walked path gives.
    let built_in = corner.tangent_in.expect("a tangent");
    let built_out = corner.tangent_out.expect("a tangent");
    println!(
        "corner {spiral_in}/{radius}/{spiral_out} {deflection} degrees {}: tangent in {built_in:.4} and {tangent_in:.4}, tangent out {built_out:.4} and {tangent_out:.4}",
        if right { "right" } else { "left" }
    );
    // The tangent to spiral point is at the vertex less the tangent length.
    let start = TO_VERTEX - tangent_in;
    let mut worst_position = 0.0f64;
    let mut worst_bearing = 0.0f64;
    let mut along = 0.0f64;
    while along <= path.length + 1e-9 {
        let (position, heading) = path.at(along);
        let chainage = 100.0 + start + along;
        let point = match built.point_at(chainage, 0.0) {
            Ok(point) => point,
            Err(error) => {
                println!("the chainage {chainage} is not on the corner: {error}");
                worst_position = f64::INFINITY;
                break;
            }
        };
        let easting = EAST + position[0];
        let northing = NORTH + start + position[1];
        let difference = ((point.easting - easting).powi(2) + (point.northing - northing).powi(2))
            .sqrt();
        worst_position = worst_position.max(difference);
        let turn = (point.bearing - heading).rem_euclid(2.0 * PI);
        worst_bearing = worst_bearing.max(turn.min(2.0 * PI - turn));
        along += 1.0;
    }
    println!(
        "the largest difference along the corner was {worst_position:.9} m and {} seconds of bearing",
        worst_bearing.to_degrees() * 3600.0
    );
    assert!(
        close(built_in, tangent_in, POSITION_TOLERANCE),
        "the tangent in was {built_in} and the path gives {tangent_in}"
    );
    assert!(
        close(built_out, tangent_out, POSITION_TOLERANCE),
        "the tangent out was {built_out} and the path gives {tangent_out}"
    );
    assert!(
        worst_position <= POSITION_TOLERANCE,
        "the position was out by {worst_position} m"
    );
    assert!(
        worst_bearing <= BEARING_TOLERANCE,
        "the bearing was out by {} seconds",
        worst_bearing.to_degrees() * 3600.0
    );
}

/// The entry spiral of a corner: the first clothoid of the alignment.
fn entry_spiral(built: &horizontal::Horizontal) -> (usize, horizontal::SpiralData) {
    let mut found = None;
    for (index, element) in built.elements.iter().enumerate() {
        if let ElementKind::Spiral(data) = element.kind {
            if data.spiral_in {
                found = Some((index, data));
                break;
            }
        }
    }
    found.expect("the corner should have an entry spiral")
}

/// The exit spiral of a corner: the last clothoid of the alignment.
///
/// The straight that follows the corner is the last element, so the exit
/// spiral has to be looked for.
fn exit_spiral(built: &horizontal::Horizontal) -> (usize, horizontal::SpiralData) {
    let mut found = None;
    for (index, element) in built.elements.iter().enumerate() {
        if let ElementKind::Spiral(data) = element.kind {
            if !data.spiral_in {
                found = Some((index, data));
            }
        }
    }
    found.expect("the corner should have an exit spiral")
}

#[test]
fn a_right_hand_corner_is_the_path_made_by_adding_up_the_curvature() {
    check_corner(60.0, 200.0, 60.0, 40.0, true);
}

#[test]
fn a_left_hand_corner_is_the_path_made_by_adding_up_the_curvature() {
    check_corner(60.0, 200.0, 60.0, 40.0, false);
}

#[test]
fn a_corner_with_a_clothoid_of_a_different_length_at_each_end_is_the_path_made_by_adding_up_the_curvature()
{
    check_corner(40.0, 250.0, 80.0, 40.0, false);
    check_corner(80.0, 250.0, 40.0, 40.0, true);
}

#[test]
fn a_corner_with_a_large_turn_is_the_path_made_by_adding_up_the_curvature() {
    check_corner(120.0, 150.0, 120.0, 75.0, true);
    check_corner(120.0, 150.0, 120.0, 75.0, false);
}

#[test]
fn a_corner_with_a_small_a_and_a_corner_with_a_large_a_are_the_path_made_by_adding_up_the_curvature() {
    check_corner(15.0, 40.0, 15.0, 60.0, false);
    check_corner(120.0, 600.0, 120.0, 60.0, true);
}

#[test]
fn the_exit_spiral_is_the_entry_spiral_of_the_reversed_alignment() {
    // A corner of 40 m of clothoid, an arc of 250 m and 80 m of clothoid,
    // turning 40 degrees to the left.
    let design = corner_alignment(40.0, 250.0, 80.0, 40.0_f64.to_radians(), false);
    let built = horizontal::build(&design).expect("the corner should build");
    // The exit spiral is the last clothoid of the corner.
    let (index, data) = exit_spiral(&built);
    let exit = &built.elements[index];
    let a_squared = data.parameter_a * data.parameter_a;
    let sign = if data.turn >= 0.0 { 1.0 } else { -1.0 };
    // Walked back from the spiral to tangent point, the exit spiral is the
    // entry spiral of the alignment read backwards: the curvature grows
    // from nothing to the radius of the arc.
    let heading_out = heading_of_bearing(exit.bearing_out);
    for back in [0.0, 5.0, 20.0, 40.0, data.length] {
        let (dx, dy) = spiral::spiral_in_delta(heading_out + PI, a_squared, back, -sign);
        let point = built
            .point_at_along(exit.along_end - back, 0.0)
            .expect("a point on the exit spiral");
        assert!(
            close(point.easting, exit.end[0] + dx, 1e-6),
            "the easting was {} and the reversed entry spiral gives {}",
            point.easting,
            exit.end[0] + dx
        );
        assert!(
            close(point.northing, exit.end[1] + dy, 1e-6),
            "the northing was {} and the reversed entry spiral gives {}",
            point.northing,
            exit.end[1] + dy
        );
        // And the heading there.
        let heading = heading_out - sign * spiral::spiral_turn(a_squared, back);
        let bearing = bearing_of_heading(heading);
        let turn = (point.bearing - bearing).rem_euclid(2.0 * PI);
        assert!(
            turn.min(2.0 * PI - turn) <= 1e-9,
            "the bearing was {} and the reversed entry spiral gives {}",
            point.bearing,
            bearing
        );
    }
}

#[test]
fn the_radius_on_a_clothoid_is_the_radius_of_the_curve_at_that_point() {
    let design = corner_alignment(40.0, 250.0, 80.0, 40.0_f64.to_radians(), false);
    let built = horizontal::build(&design).expect("the corner should build");
    let (entry_index, _) = entry_spiral(&built);
    let (exit_index, _) = exit_spiral(&built);
    let entry = &built.elements[entry_index];
    let exit = &built.elements[exit_index];
    // At the tangent to spiral point the curve is straight, so there is no
    // radius there.
    let at_ts = built
        .point_at_along(entry.along_start, 0.0)
        .expect("a point");
    assert_eq!(at_ts.radius, None);
    // At the spiral to curve point the radius is the radius of the arc.
    let at_sc = built
        .point_at_along(entry.along_end, 0.0)
        .expect("a point");
    assert!(close(at_sc.radius.expect("a radius"), 250.0, 1e-9));
    // The same at the curve to spiral point.
    let at_cs = built
        .point_at_along(exit.along_start, 0.0)
        .expect("a point");
    assert!(close(at_cs.radius.expect("a radius"), 250.0, 1e-9));
    // And at the spiral to tangent point the curve is straight again.
    let at_st = built
        .point_at_along(exit.along_end, 0.0)
        .expect("a point");
    assert_eq!(at_st.radius, None);
    // Half way along the exit spiral the radius is twice the radius of the
    // arc, because the curvature falls away to nothing.
    let half = built
        .point_at_along(exit.along_start + exit.length / 2.0, 0.0)
        .expect("a point");
    assert!(close(half.radius.expect("a radius"), 500.0, 1e-9));
}

#[test]
fn the_chainage_of_a_point_on_the_exit_spiral_is_where_the_spiral_is() {
    let design = corner_alignment(40.0, 250.0, 80.0, 40.0_f64.to_radians(), false);
    let built = horizontal::build(&design).expect("the corner should build");
    let (index, _) = exit_spiral(&built);
    let exit = &built.elements[index];
    for fraction in [0.25, 0.5, 0.75] {
        let along = exit.along_start + exit.length * fraction;
        // A point on the exit spiral.
        let point = built
            .point_at_along(along, 0.0)
            .expect("a point on the spiral");
        let answer = built
            .chainage_of(point.easting, point.northing)
            .expect("an answer");
        assert!(
            close(answer.along, along, POSITION_TOLERANCE),
            "the station was {} and the point is at {along}",
            answer.along
        );
        assert!(
            close(answer.offset, 0.0, POSITION_TOLERANCE),
            "the offset was {} and the point is on the centre line",
            answer.offset
        );
        assert!(
            close(answer.distance, 0.0, POSITION_TOLERANCE),
            "the distance was {} and the point is on the spiral",
            answer.distance
        );
        // And five metres to the right of it.
        let right = built
            .point_at_along(along, 5.0)
            .expect("a point off the spiral");
        let answer = built
            .chainage_of(right.easting, right.northing)
            .expect("an answer");
        assert!(
            close(answer.along, along, 0.01),
            "the station was {} and the point is at {along}",
            answer.along
        );
        assert!(
            close(answer.offset, 5.0, 0.01),
            "the offset was {} and the point is five metres to the right",
            answer.offset
        );
    }
}
