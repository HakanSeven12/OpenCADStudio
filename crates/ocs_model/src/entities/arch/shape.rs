//! The shapes of doors, windows and openings seen from the front: the ones
//! known by a number, the frame around one, and what it leaves of the
//! rectangle around it.

use super::openings::SWING_STEP;
use glam::DVec2;
use std::f64::consts::{PI, TAU};

/// An outline, its inside on the left.
pub(super) type Ring = Vec<DVec2>;

pub(super) fn area(ring: &[DVec2]) -> f64 {
    (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum::<f64>() / 2.0
}

/// The outline of the shape `number` in a rectangle from the origin to
/// `size`, whose part above the straight sides is `rise` high. `None` for a
/// rectangle and for the shapes with one side lower than the other, of which
/// the number does not say which: those stay rectangles.
pub(super) fn outline(number: i32, size: DVec2, rise: f64) -> Option<Ring> {
    let (w, h) = (size.x, size.y);
    let half = w / 2.0;
    let arc = |centre: DVec2, radii: DVec2, from: f64, to: f64| {
        let steps = ((to - from).abs() / SWING_STEP).ceil().max(1.0) as usize;
        (0..=steps).map(move |i| centre + radii * DVec2::from_angle(from + (to - from) * i as f64 / steps as f64))
    };
    let foot = [DVec2::ZERO, DVec2::new(w, 0.0)];
    let spring = h - rise;
    let rises = rise > 0.0 && rise <= h;
    let mut ring: Ring = match number {
        // Round and oval.
        1 | 4 => arc(size / 2.0, size / 2.0, 0.0, TAU).collect(),
        // Half round.
        2 => arc(DVec2::new(half, 0.0), DVec2::new(half, h), 0.0, PI).collect(),
        // Arched: a part of a circle, or half an ellipse where that would
        // be wider than the opening.
        5 if rises => {
            let radius = (half * half + rise * rise) / (2.0 * rise);
            let (centre, radii, from) = if rise < half {
                (h - radius, DVec2::splat(radius), (radius - rise).atan2(half))
            } else {
                (spring, DVec2::new(half, rise), 0.0)
            };
            foot.into_iter().chain(arc(DVec2::new(half, centre), radii, from, PI - from)).collect()
        }
        // Gothic: two arcs that leave the sides straight up.
        7 if rises && rise >= half => {
            let radius = (half * half + rise * rise) / (2.0 * half);
            let to = rise.atan2(half - (w - radius));
            let right = arc(DVec2::new(w - radius, spring), DVec2::splat(radius), 0.0, to);
            let left = arc(DVec2::new(radius, spring), DVec2::splat(radius), PI - to, PI);
            foot.into_iter().chain(right).chain(left).collect()
        }
        // Isosceles triangle.
        8 => foot.into_iter().chain([DVec2::new(half, h)]).collect(),
        // Peak pentagon.
        10 if rises => foot
            .into_iter()
            .chain([DVec2::new(w, spring), DVec2::new(half, h), DVec2::new(0.0, spring)])
            .collect(),
        // Octagon.
        11 => {
            let (x, y) = (w / (2.0 + 2.0_f64.sqrt()), h / (2.0 + 2.0_f64.sqrt()));
            [(x, 0.0), (w - x, 0.0), (w, y), (w, h - y), (w - x, h), (x, h), (0.0, h - y), (0.0, y)]
                .map(DVec2::from)
                .to_vec()
        }
        // Hexagon.
        12 => [(w / 4.0, 0.0), (w * 0.75, 0.0), (w, h / 2.0), (w * 0.75, h), (w / 4.0, h), (0.0, h / 2.0)]
            .map(DVec2::from)
            .to_vec(),
        _ => return None,
    };
    let near = 1e-9 * size.length();
    ring.dedup_by(|a, b| a.distance(*b) <= near);
    if ring.first().zip(ring.last()).is_some_and(|(a, b)| a.distance(*b) <= near) {
        ring.pop();
    }
    Some(ring)
}

/// `ring` drawn in by `width`; a side along the foot stays when `on_foot`.
/// `None` when nothing is left between the sides.
pub(super) fn inset(ring: &[DVec2], width: f64, on_foot: bool) -> Option<Ring> {
    let n = ring.len();
    let side = |i: usize| {
        let (a, b) = (ring[i % n], ring[(i + 1) % n]);
        let way = (b - a).normalize_or_zero();
        let by = if on_foot && is_foot(a, b) { 0.0 } else { width };
        (a + way.perp() * by, way)
    };
    let inner: Ring = (0..n)
        .map(|i| {
            let ((p, d), (q, e)) = (side(i + n - 1), side(i));
            let cross = d.perp_dot(e);
            // Sides that go on straight have no corner to work out.
            if cross.abs() < 1e-9 { q } else { p + d * ((q - p).perp_dot(e) / cross) }
        })
        .collect();
    let kept = (0..n).all(|i| (inner[(i + 1) % n] - inner[i]).dot(ring[(i + 1) % n] - ring[i]) > 0.0);
    kept.then_some(inner)
}

fn is_foot(a: DVec2, b: DVec2) -> bool {
    let near = 1e-9 * a.distance(b);
    a.y.abs() <= near && b.y.abs() <= near
}

/// The rings of the board between an outline and the same drawn in: open at
/// the foot when that did not move.
pub(super) fn frame(outer: &[DVec2], inner: &[DVec2], on_foot: bool) -> Vec<Ring> {
    let n = outer.len();
    match (0..n).find(|&i| on_foot && is_foot(outer[i], outer[(i + 1) % n])) {
        Some(foot) => {
            let around = |ring: &[DVec2]| (1..=n).map(|k| ring[(foot + k) % n]).collect::<Ring>();
            vec![around(outer).into_iter().chain(around(inner).into_iter().rev()).collect()]
        }
        None => vec![outer.to_vec(), inner.to_vec()],
    }
}

/// The part of `ring` between two heights of `x`.
pub(super) fn between(ring: &[DVec2], [from, to]: [f64; 2]) -> Option<Ring> {
    let mut ring = ring.to_vec();
    for (limit, sign) in [(from, 1.0), (to, -1.0)] {
        let inside = |p: DVec2| (p.x - limit) * sign;
        let cut = |a: DVec2, b: DVec2| a.lerp(b, inside(a) / (inside(a) - inside(b)));
        ring = (0..ring.len())
            .flat_map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let crossing = (inside(a) * inside(b) < 0.0).then(|| cut(a, b));
                (inside(a) >= 0.0).then_some(a).into_iter().chain(crossing)
            })
            .collect();
    }
    (ring.len() > 2 && area(&ring).abs() > 1e-9 * (to - from) * (to - from)).then_some(ring)
}

/// What `ring` leaves of the rectangle `low`–`high` it touches: the outline
/// of each corner, and how many of its points are on `ring`.
pub(super) fn corners(ring: &[DVec2], low: DVec2, high: DVec2) -> Vec<(Ring, usize)> {
    let size = high - low;
    let near = 1e-6 * size.min_element();
    // Along the rectangle, a whole number at each corner.
    let place = |p: DVec2| {
        let share = (p - low) / size;
        if (p.y - low.y).abs() <= near {
            Some(share.x)
        } else if (p.x - high.x).abs() <= near {
            Some(1.0 + share.y)
        } else if (p.y - high.y).abs() <= near {
            Some(3.0 - share.x)
        } else if (p.x - low.x).abs() <= near {
            Some(4.0 - share.y)
        } else {
            None
        }
    };
    let n = ring.len();
    let touching: Vec<(usize, f64)> = (0..n).filter_map(|i| Some((i, place(ring[i])?))).collect();
    let mut left = Vec::new();
    for (k, &(from, start)) in touching.iter().enumerate() {
        let (to, end) = touching[(k + 1) % touching.len()];
        let mut piece: Ring = (0..=(to + n - from) % n).map(|i| ring[(from + i) % n]).collect();
        let on_ring = piece.len();
        let end = start + (end - start).rem_euclid(4.0);
        let between = (start.floor() as i32 + 1..=end.ceil() as i32 - 1).filter(|c| {
            let c = f64::from(*c);
            c > start + 1e-6 && c < end - 1e-6
        });
        piece.extend(between.rev().map(|corner| match corner % 4 {
            0 => low,
            1 => DVec2::new(high.x, low.y),
            2 => high,
            _ => DVec2::new(low.x, high.y),
        }));
        if on_ring > 1 && area(&piece).abs() > near * near {
            left.push((piece, on_ring));
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each shape fills its rectangle together with the corners it leaves,
    /// and its frame is as wide as asked for.
    #[test]
    fn shapes_and_their_corners_fill_the_rectangle() {
        let size = DVec2::new(1.8, 2.1);
        for (number, rise) in [(1, 0.0), (2, 0.0), (4, 0.0), (5, 0.3), (5, 1.2), (7, 1.0), (8, 0.0), (10, 0.4), (11, 0.0), (12, 0.0)] {
            let ring = outline(number, size, rise).unwrap();
            let left: f64 = corners(&ring, DVec2::ZERO, size).iter().map(|(ring, _)| area(ring).abs()).sum();
            assert!((area(&ring) + left - size.x * size.y).abs() < 1e-9, "shape {number}: {} + {left}", area(&ring));
            let inner = inset(&ring, 0.05, true).unwrap();
            let board: f64 = match &frame(&ring, &inner, true)[..] {
                [one] => area(one),
                rings => area(&rings[0]) - area(&rings[1]),
            };
            assert!((board - (area(&ring) - area(&inner))).abs() < 1e-9, "frame of shape {number}");
            let halves: f64 = [[0.0, 0.9], [0.9, 1.8]].iter().map(|x| area(&between(&ring, *x).unwrap())).sum();
            assert!((halves - area(&ring)).abs() < 1e-9, "halves of shape {number}");
        }
        assert!(outline(0, size, 0.0).is_none() && outline(6, size, 0.3).is_none());
    }
}
