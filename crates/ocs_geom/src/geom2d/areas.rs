//! Areas given by closed rings under the even-odd rule: joined, shared, and
//! with other areas taken out of them.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;
use i_overlay::float::simplify::SimplifyShape;

type Ring = Vec<[f64; 2]>;

/// What `pieces` cover together. They are wound the same way and may overlap.
pub fn joined_areas(pieces: &[Ring]) -> Vec<Ring> {
    if pieces.is_empty() {
        return Vec::new();
    }
    let shapes = pieces.to_vec().simplify_shape(FillRule::NonZero);
    shapes.into_iter().flatten().collect()
}

/// What is left of the area within `rings` without `pieces`, which are wound the
/// same way and may overlap.
pub fn area_without(rings: &[Ring], pieces: &[Ring]) -> Vec<Ring> {
    if rings.is_empty() || pieces.is_empty() {
        return rings.to_vec();
    }
    overlay(rings, pieces.to_vec(), OverlayRule::Difference)
}

/// The part of the area within `rings` that `pieces` cover, which are wound the
/// same way and may overlap.
pub fn area_within(rings: &[Ring], pieces: &[Ring]) -> Vec<Ring> {
    if rings.is_empty() || pieces.is_empty() {
        return Vec::new();
    }
    overlay(rings, pieces.to_vec(), OverlayRule::Intersect)
}

fn overlay(rings: &[Ring], others: Vec<Ring>, rule: OverlayRule) -> Vec<Ring> {
    // Holes run the other way round after this, so that one rule serves both.
    let area = rings.to_vec().simplify_shape(FillRule::EvenOdd);
    let area: Vec<Ring> = area.into_iter().flatten().collect();
    if area.is_empty() {
        return area;
    }
    let shapes = FloatOverlay::with_subj_and_clip(&area, &others).overlay(rule, FillRule::NonZero);
    shapes
        .into_iter()
        .flatten()
        .filter(|ring| ring.len() >= 3)
        .collect()
}

/// Several rings as one, for whoever takes a single ring under the even-odd rule:
/// each is walked from the first point of the first, and the way there is the way
/// back.
pub fn as_one_ring(rings: &[Ring]) -> Ring {
    let mut rings = rings.iter().filter(|ring| !ring.is_empty());
    let Some(first) = rings.next() else {
        return Ring::new();
    };
    let mut one = first.clone();
    let mut closed = false;
    for ring in rings {
        if !closed {
            one.push(first[0]);
            closed = true;
        }
        one.extend(ring);
        one.extend([ring[0], first[0]]);
    }
    one
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom2d::signed_area;

    fn square(x: f64, y: f64, side: f64) -> Ring {
        vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side]]
    }

    fn total(rings: &[Ring]) -> f64 {
        rings.iter().map(|ring| signed_area(ring)).sum()
    }

    /// Whether `ring` holds the point under the even-odd rule.
    fn holds(ring: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let crossed = |(a, b): &(&[f64; 2], &[f64; 2])| {
            (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        };
        sides.filter(crossed).count() % 2 == 1
    }

    #[test]
    fn overlapping_pieces_are_taken_out_once() {
        let left = area_without(
            &[square(0.0, 0.0, 10.0)],
            &[square(2.0, 2.0, 4.0), square(4.0, 4.0, 4.0)],
        );
        assert!((total(&left) - (100.0 - 28.0)).abs() < 1e-6, "{left:?}");
        assert!(area_without(&[square(1.0, 1.0, 2.0)], &[square(0.0, 0.0, 9.0)]).is_empty());
    }

    /// The hole of an area stays a hole whichever way its ring runs.
    #[test]
    fn a_hole_stays_open_however_it_is_wound() {
        let mut hole = square(4.0, 4.0, 2.0);
        for _ in 0..2 {
            let area = [square(0.0, 0.0, 10.0), hole.clone()];
            let left = area_without(&area, &[square(8.0, 0.0, 10.0)]);
            assert!((total(&left) - (80.0 - 4.0)).abs() < 1e-6, "{left:?}");
            hole.reverse();
        }
    }

    #[test]
    fn the_part_two_areas_share_far_from_the_origin() {
        let (x, y) = (350_000.0, 6_300_000.0);
        let shared = area_within(&[square(x, y, 2.0)], &[square(x + 1.0, y + 1.0, 5.0)]);
        assert!((total(&shared) - 1.0).abs() < 1e-6, "{shared:?}");
    }

    #[test]
    fn joined_areas_count_what_two_cover_once() {
        let joined = joined_areas(&[square(0.0, 0.0, 2.0), square(1.0, 0.0, 2.0)]);
        assert!((total(&joined) - 6.0).abs() < 1e-6, "{joined:?}");
    }

    #[test]
    fn one_ring_shows_what_several_do() {
        let rings = [
            square(0.0, 0.0, 10.0),
            square(4.0, 4.0, 2.0),
            square(20.0, 0.0, 3.0),
        ];
        let one = as_one_ring(&rings);
        for x in 0..25 {
            for y in 0..11 {
                let at = [f64::from(x) + 0.31, f64::from(y) + 0.17];
                let several = rings.iter().filter(|ring| holds(ring, at)).count() % 2 == 1;
                assert_eq!(holds(&one, at), several, "{at:?}");
            }
        }
        assert_eq!(as_one_ring(&rings[..1]), rings[0]);
    }
}
