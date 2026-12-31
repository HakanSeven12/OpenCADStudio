//! A Perpendicular snap the user asked for by name: `PER` typed, or picked
//! from the snap menu, while a base point exists.
//!
//! Asking for the snap names the object: the one under the cursor answers,
//! and the foot may land anywhere along it, far from the cursor or on the
//! extension of a straight piece. A running Perpendicular osnap keeps the
//! ordinary rule (the foot itself must fall inside the aperture), so it never
//! pulls the cursor away from where the user is pointing.
//!
//! The geometry is pure functions over plain values; the one `Snapper`
//! method only gathers their inputs from the wires near the cursor.

use glam::{DVec3, Mat4};
use iced::{Point, Rectangle};

use super::wire_source::WireSource;
use super::{
    curves_in_frame, dist2_to_segment, wire_plane, wire_source, world_to_screen, wp_f64,
    SnapResult, SnapType, Snapper,
};
use crate::display::wire_model::WireModel;
use ocs_geom::geom2d::Curve;

/// How much nearer, in pixels, another object must pass the cursor before it
/// takes over from the one already answering. Without it the foot jumps
/// between two objects at every pixel where they cross.
const SWITCH_MARGIN_PX: f32 = 3.0;

/// The foot of the perpendicular from `base` onto the line through `a` and
/// `b`, however far along it lies, with the end of the segment it extends
/// past when it falls outside `a`–`b`. `None` for a degenerate segment.
pub(super) fn foot_on_line(base: DVec3, a: DVec3, b: DVec3) -> Option<(DVec3, Option<DVec3>)> {
    let along = b - a;
    let len2 = along.length_squared();
    if len2.is_nan() || len2 <= 1e-24 {
        return None;
    }
    let t = (base - a).dot(along) / len2;
    let foot = a + along * t;
    let extends_from = if t < 0.0 {
        Some(a)
    } else if t > 1.0 {
        Some(b)
    } else {
        None
    };
    foot.is_finite().then_some((foot, extends_from))
}

/// The segment of a screen polyline nearest `cursor`: its index and its
/// distance in pixels. Pieces with a non-finite end (breaks) are skipped.
pub(super) fn nearest_segment(points: &[Point], cursor: Point) -> Option<(usize, f32)> {
    points
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair.iter().all(|p| p.x.is_finite() && p.y.is_finite()))
        .map(|(index, pair)| (index, dist2_to_segment(cursor, pair[0], pair[1]).sqrt()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Which object the cursor is on, given each one's distance from it in
/// pixels: the nearest inside `radius`, except that the object answering the
/// previous frame keeps answering until another passes clearly nearer.
pub(super) fn object_under_cursor(
    distances: &[f32],
    radius: f32,
    previous: Option<usize>,
) -> Option<usize> {
    let nearest = distances
        .iter()
        .enumerate()
        .filter(|(_, d)| **d < radius)
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(index, _)| index)?;
    match previous {
        Some(kept)
            if distances.get(kept).is_some_and(|d| {
                *d < radius && *d <= distances[nearest] + SWITCH_MARGIN_PX
            }) =>
        {
            Some(kept)
        }
        _ => Some(nearest),
    }
}

impl Snapper {
    /// The Perpendicular snap the user asked for, on the object under the
    /// cursor. `None` when no such snap is pending, there is no base point,
    /// or the cursor is on no object: the ordinary evaluation then runs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn requested_perpendicular<W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
        if self.pending_override() != Some(Some(SnapType::Perpendicular)) {
            return None;
        }
        let base = self.from_point?;
        let screen = |world: DVec3| world_to_screen(world, view_rot, eye, bounds);

        let under: Vec<(&WireModel, usize, f32)> = wires
            .iter()
            .filter(|wire| {
                wire.points.len() >= 2 && !wire.is_node_marker() && !wire.is_display_only()
            })
            .filter_map(|wire| {
                let points: Vec<Point> = (0..wire.points.len())
                    .map(|index| screen(wp_f64(wire, index)))
                    .collect();
                nearest_segment(&points, cursor_screen)
                    .map(|(segment, distance)| (wire, segment, distance))
            })
            .collect();
        let distances: Vec<f32> = under.iter().map(|(_, _, d)| *d).collect();
        let previous_handle = previous
            .filter(|hit| hit.snap_type == SnapType::Perpendicular)
            .and_then(|hit| hit.source)
            .map(|source| source.handle);
        let previous_index = previous_handle.and_then(|handle| {
            under
                .iter()
                .position(|(wire, _, _)| wire_source(wire).map(|s| s.handle) == Some(handle))
        });
        let picked = object_under_cursor(&distances, self.osnap_radius_px, previous_index)?;
        let (wire, segment, _) = under[picked];

        let (foot, extends_from) = foot_on_wire(wire, segment, base, cursor_world, |world| {
            let at = screen(world);
            let dx = at.x - cursor_screen.x;
            let dy = at.y - cursor_screen.y;
            dx * dx + dy * dy
        })?;
        let foot_screen = screen(foot);
        if !self.snap_in_bounds(foot_screen, bounds) {
            return None;
        }
        Some(SnapResult {
            world: foot,
            screen: foot_screen,
            snap_type: SnapType::Perpendicular,
            tangent_obj: None,
            deferred: None,
            extension_base: extends_from.map(screen),
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: wire_source(wire),
            secondary_source: None,
            model_point: None,
        })
    }
}

/// The perpendicular foot from `base` on the piece of `wire` the cursor is
/// on. A straight piece is taken whole, extension included; a curve offers
/// its own feet (a circle's near and far side) and the one nearest the cursor
/// (by `cursor_d2`) wins.
fn foot_on_wire(
    wire: &WireModel,
    segment: usize,
    base: DVec3,
    cursor_world: DVec3,
    cursor_d2: impl Fn(DVec3) -> f32,
) -> Option<(DVec3, Option<DVec3>)> {
    if wire.tangent_geoms.is_empty() {
        return foot_on_line(base, wp_f64(wire, segment), wp_f64(wire, segment + 1));
    }
    // A wire with curves: find the exact curve the cursor is on rather than
    // the tessellation chord, which would give a foot off the arc.
    let frame = wire_plane(wire)?;
    let curves = curves_in_frame(wire, &frame, 1e-7)?;
    let cursor = frame.to_2d(cursor_world);
    let curve = curves.iter().min_by(|a, b| {
        ocs_geom::geom2d::distance_to(a, cursor).total_cmp(&ocs_geom::geom2d::distance_to(b, cursor))
    })?;
    if let Curve::Line(line) = curve {
        return foot_on_line(base, frame.to_3d(line.start), frame.to_3d(line.end));
    }
    ocs_geom::geom2d::snap::perpendicular_from(curve, frame.to_2d(base))
        .into_iter()
        .map(|foot| frame.to_3d(foot.point))
        .min_by(|a, b| cursor_d2(*a).total_cmp(&cursor_d2(*b)))
        .map(|foot| (foot, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: DVec3, b: DVec3) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn a_foot_inside_the_segment_extends_nothing() {
        let (foot, from) =
            foot_on_line(DVec3::new(5.0, 7.0, 0.0), DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0))
                .unwrap();
        assert!(close(foot, DVec3::new(5.0, 0.0, 0.0)));
        assert_eq!(from, None);
    }

    #[test]
    fn a_foot_past_either_end_lies_on_the_extension_from_that_end() {
        let a = DVec3::ZERO;
        let b = DVec3::new(10.0, 0.0, 0.0);
        let (foot, from) = foot_on_line(DVec3::new(25.0, 3.0, 0.0), a, b).unwrap();
        assert!(close(foot, DVec3::new(25.0, 0.0, 0.0)));
        assert_eq!(from, Some(b));
        let (foot, from) = foot_on_line(DVec3::new(-40.0, -3.0, 0.0), a, b).unwrap();
        assert!(close(foot, DVec3::new(-40.0, 0.0, 0.0)));
        assert_eq!(from, Some(a));
    }

    #[test]
    fn a_degenerate_segment_has_no_foot() {
        assert!(foot_on_line(DVec3::ONE, DVec3::ZERO, DVec3::ZERO).is_none());
    }

    #[test]
    fn the_segment_nearest_the_cursor_is_found_and_breaks_are_skipped() {
        let points = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(f32::NAN, f32::NAN),
            Point::new(100.0, 50.0),
            Point::new(100.0, 100.0),
        ];
        let (segment, distance) = nearest_segment(&points, Point::new(97.0, 70.0)).unwrap();
        assert_eq!(segment, 3);
        assert!((distance - 3.0).abs() < 1e-4);
    }

    #[test]
    fn the_nearest_object_inside_the_aperture_answers() {
        assert_eq!(object_under_cursor(&[12.0, 4.0, 30.0], 25.0, None), Some(1));
        assert_eq!(object_under_cursor(&[26.0, 40.0], 25.0, None), None);
        assert_eq!(object_under_cursor(&[], 25.0, None), None);
    }

    #[test]
    fn the_previous_object_keeps_answering_until_another_is_clearly_nearer() {
        // Two lines crossing near the cursor: a pixel's difference keeps the
        // one already answering.
        assert_eq!(object_under_cursor(&[5.0, 4.0], 25.0, Some(0)), Some(0));
        // Clearly nearer: the other takes over.
        assert_eq!(object_under_cursor(&[9.0, 1.0], 25.0, Some(0)), Some(1));
        // Out of the aperture: never kept.
        assert_eq!(object_under_cursor(&[30.0, 24.0], 25.0, Some(0)), Some(1));
    }
}
