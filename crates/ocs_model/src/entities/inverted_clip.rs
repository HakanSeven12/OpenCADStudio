//! The boundary of an inverted clip (XCLIP, Invert), which hides what is inside it. A
//! drawing keeps it as one closed line around the block and around the part cut out of it,
//! joined by a slit, with the boundary as it was drawn beside it.

use document::objects::ObjectType;
use document::types::Vector2;
use document::Document;

/// A rectangle's two corners as its four, in drawing order.
pub fn rectangle_corners(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    vec![a, [b[0], a[1]], b, [a[0], b[1]]]
}

fn sides(boundary: &[[f64; 2]]) -> impl Iterator<Item = (&[f64; 2], &[f64; 2])> {
    boundary.iter().zip(boundary.iter().cycle().skip(1))
}

fn is_clockwise(boundary: &[[f64; 2]]) -> bool {
    let Some(&[x, y]) = boundary.first() else {
        return false;
    };
    let turn = |(a, b): (&[f64; 2], &[f64; 2])| (a[0] - x) * (b[1] - y) - (a[1] - y) * (b[0] - x);
    sides(boundary).map(turn).sum::<f64>() < 0.0
}

/// A closed boundary counterclockwise, up to its corner farthest to the left: the upper one
/// of two. A slit that leaves it there to the left crosses none of its sides, nor does it
/// come back to a corner that is there twice.
fn up_to_the_left(boundary: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut turned = boundary.to_vec();
    turned.dedup();
    while turned.len() > 1 && turned.first() == turned.last() {
        turned.pop();
    }
    if is_clockwise(boundary) {
        turned.reverse();
    }
    let left = |a: &&[f64; 2], b: &&[f64; 2]| a[0].total_cmp(&b[0]).then(b[1].total_cmp(&a[1]));
    let last = turned.iter().min_by(left).copied();
    if let Some(last) = last.and_then(|last| turned.iter().position(|at| *at == last)) {
        turned.rotate_left(last + 1);
    }
    turned
}

/// A boundary as the drawing keeps it beside the ring of an inverted clip: a rectangle from
/// its lower left corner to its upper right one, and any other as the ring runs around it.
pub fn drawn_boundary(boundary: &[[f64; 2]]) -> Vec<[f64; 2]> {
    match boundary {
        [a, b] => vec![
            [a[0].min(b[0]), a[1].min(b[1])],
            [a[0].max(b[0]), a[1].max(b[1])],
        ],
        _ => up_to_the_left(boundary),
    }
}

/// The ring that shows only what lies outside `inner`: the block's extents grown by 5 % on
/// each side, joined to the boundary by a hairline slit — the polygon the reference stores
/// for an inverted clip. The slit runs left from the corner of the boundary farthest to the
/// left, whichever way that was drawn: one that crosses it is no polygon, and other programs
/// refuse the whole file.
pub fn inverted_ring(inner: &[[f64; 2]], extents: ([f64; 2], [f64; 2])) -> Vec<[f64; 2]> {
    let (lo, hi) = extents;
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let pad = size * 0.05;
    let (x0, y0, x1, y1) = (
        lo[0].min(inner.iter().map(|p| p[0]).fold(f64::MAX, f64::min)) - pad,
        lo[1].min(inner.iter().map(|p| p[1]).fold(f64::MAX, f64::min)) - pad,
        hi[0].max(inner.iter().map(|p| p[0]).fold(f64::MIN, f64::max)) + pad,
        hi[1].max(inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max)) + pad,
    );
    joined_by_a_slit(up_to_the_left(inner), [x0, y0, x1, y1], size * 4e-6)
}

fn joined_by_a_slit(inner: Vec<[f64; 2]>, [x0, y0, x1, y1]: [f64; 4], width: f64) -> Vec<[f64; 2]> {
    let mut ring = inner;
    let Some(&last) = ring.last() else {
        return ring;
    };
    ring.extend([
        [x0, last[1]],
        [x0, y1],
        [x1, y1],
        [x1, y0],
        [x0, y0],
        [x0, last[1] - width],
        [last[0], last[1] - width],
    ]);
    ring
}

/// Turns the boundaries of inverted clips that were kept as they were drawn, as versions
/// before did: from most sides the slit crosses them, and other programs refuse the whole
/// file. What another program wrote stays as it is.
pub fn mend_inverted_clips(doc: &mut Document) {
    // A triangle and the seven corners around the block, at least: to look for the record of
    // every other clip is dear.
    let filters = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            ObjectType::SpatialFilter(filter) if filter.boundary_points.len() >= 10 => {
                Some(*handle)
            }
            _ => None,
        });
    for filter in filters.collect::<Vec<_>>() {
        let points = |list: &[Vector2]| list.iter().map(|at| [at.x, at.y]).collect::<Vec<_>>();
        let mended = doc
            .inverted_clip(filter)
            .and_then(|clip| mended(&points(&clip.boundary), &points(&clip.stored)));
        let Some((drawn, ring)) = mended else {
            continue;
        };
        let points = |list: Vec<[f64; 2]>| {
            list.into_iter()
                .map(|[x, y]| Vector2::new(x, y))
                .collect::<Vec<_>>()
        };
        if let Some(ObjectType::SpatialFilter(spatial)) = doc.objects.get_mut(&filter) {
            spatial.boundary_points = points(ring);
        }
        doc.set_inverted_clip(filter, &points(drawn));
    }
}

/// Whether something of a boundary lies to the left of its last corner, where the slit runs.
fn is_in_the_way(boundary: &[[f64; 2]]) -> bool {
    let Some(&[x, y]) = boundary.last() else {
        return false;
    };
    let nothing = 1e-9
        * boundary
            .iter()
            .fold(0.0, |size: f64, at| size.max((at[0] - x).abs()));
    sides(boundary).any(|(a, b)| {
        let level = a[1] == b[1];
        let across = (a[1].min(b[1])..=a[1].max(b[1])).contains(&y);
        let at = if level {
            a[0].min(b[0])
        } else {
            a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        };
        across && at < x - nothing
    })
}

/// The corners of an outline.
type Corners = Vec<[f64; 2]>;

/// The boundary and the ring of an inverted clip as they should be, when they are not.
fn mended(drawn: &[[f64; 2]], ring: &[[f64; 2]]) -> Option<(Corners, Corners)> {
    let corners = match drawn {
        [a, b] => rectangle_corners(*a, *b),
        _ => drawn.to_vec(),
    };
    // Around the boundary as it was drawn, and then around the block.
    let around = ring.strip_prefix(&corners[..])?;
    let &[[x0, from], [_, y1], [x1, _], [_, y0], _, [_, back], _] = around else {
        return None;
    };
    let last = *corners.last()?;
    let ours = [
        [x0, last[1]],
        [x0, y1],
        [x1, y1],
        [x1, y0],
        [x0, y0],
        [x0, back],
        [last[0], back],
    ];
    let holds = |at: &[f64; 2]| (x0..x1).contains(&at[0]) && (y0..y1).contains(&at[1]);
    if around != ours || back >= from || !corners.iter().all(holds) {
        return None;
    }
    (is_clockwise(&corners) || is_in_the_way(&corners)).then(|| {
        let ring = joined_by_a_slit(up_to_the_left(&corners), [x0, y0, x1, y1], from - back);
        (drawn_boundary(drawn), ring)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::objects::SpatialFilter;
    use document::types::Handle;

    type Points = Vec<[f64; 2]>;

    const EXTENTS: ([f64; 2], [f64; 2]) = ([0.0, 0.0], [20.0, 10.0]);

    /// A rectangle from each of its corners, and a boundary that goes in at a corner, from
    /// each of its corners and both ways round.
    fn drawn_every_way() -> Vec<Points> {
        let corners = [[5.0, 2.0], [15.0, 2.0], [15.0, 8.0], [5.0, 8.0]];
        let mut drawn: Vec<Points> = (0..4)
            .map(|k| vec![corners[k], corners[(k + 2) % 4]])
            .collect();
        let corner = [
            [5.0, 2.0],
            [8.0, 2.0],
            [8.0, 6.0],
            [12.0, 6.0],
            [12.0, 2.0],
            [15.0, 2.0],
            [15.0, 8.0],
            [5.0, 8.0],
        ];
        for k in 0..corner.len() {
            let mut turned = corner.to_vec();
            turned.rotate_left(k);
            drawn.push(turned.clone());
            turned.reverse();
            drawn.push(turned);
        }
        drawn
    }

    fn corners(drawn: &[[f64; 2]]) -> Points {
        match drawn {
            [a, b] => rectangle_corners(*a, *b),
            _ => drawn.to_vec(),
        }
    }

    /// Whether a ring is a polygon: only neighbours touch, and only where they meet.
    fn is_simple(ring: &[[f64; 2]]) -> bool {
        let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if turn.abs() < 1e-12 {
                0.0
            } else {
                turn.signum()
            }
        };
        let within = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            (0..2).all(|k| (a[k].min(b[k])..=a[k].max(b[k])).contains(&c[k]))
        };
        let n = ring.len();
        (0..n).all(|i| {
            (i + 2..n).filter(|j| (j + 1) % n != i).all(|j| {
                let ([a, b], [c, d]) = ([ring[i], ring[i + 1]], [ring[j], ring[(j + 1) % n]]);
                let turns = [turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b)];
                let crosses = turns[0] != turns[1] && turns[2] != turns[3];
                let touches = turns[0] == 0.0 && within(a, b, c)
                    || turns[1] == 0.0 && within(a, b, d)
                    || turns[2] == 0.0 && within(c, d, a)
                    || turns[3] == 0.0 && within(c, d, b);
                !crosses && !touches
            })
        })
    }

    #[test]
    fn the_ring_of_an_inverted_clip_is_a_polygon_however_it_was_drawn() {
        for drawn in drawn_every_way() {
            let ring = inverted_ring(&corners(&drawn), EXTENTS);
            assert!(is_simple(&ring), "{drawn:?}: {ring:?}");
            assert_eq!(ring.len(), corners(&drawn).len() + 7);
        }
        assert_eq!(
            drawn_boundary(&[[15.0, 2.0], [5.0, 8.0]]),
            [[5.0, 2.0], [15.0, 8.0]]
        );
    }

    /// As versions before kept it: the ring runs around the boundary as that was drawn.
    fn kept_before(drawn: &[[f64; 2]]) -> (Document, Handle) {
        let points = |list: &[[f64; 2]]| {
            list.iter()
                .map(|at| Vector2::new(at[0], at[1]))
                .collect::<Vec<_>>()
        };
        let mut doc = Document::new();
        let handle = doc.allocate_handle();
        let mut filter = SpatialFilter::new();
        filter.handle = handle;
        filter.boundary_points = points(&joined_by_a_slit(
            corners(drawn),
            [-1.0, -1.0, 21.0, 11.0],
            8e-5,
        ));
        doc.objects
            .insert(handle, ObjectType::SpatialFilter(Box::new(filter)));
        doc.set_inverted_clip(handle, &points(drawn))
            .expect("a filter");
        (doc, handle)
    }

    #[test]
    fn a_clip_kept_as_it_was_drawn_is_mended_and_a_good_one_left_alone() {
        let mut left_alone = 0;
        for drawn in drawn_every_way() {
            let (mut doc, handle) = kept_before(&drawn);
            let before = doc.inverted_clip(handle).expect("an inverted clip");
            let points = |list: &[Vector2]| list.iter().map(|at| [at.x, at.y]).collect::<Points>();
            let good = is_simple(&points(&before.stored));
            mend_inverted_clips(&mut doc);
            let after = doc.inverted_clip(handle).expect("still one");
            assert_eq!(after == before, good, "{drawn:?}");
            left_alone += usize::from(good);
            assert!(is_simple(&points(&after.stored)), "{drawn:?}: {after:?}");
            assert_eq!(points(&after.stored).len(), points(&before.stored).len());
            mend_inverted_clips(&mut doc);
            assert_eq!(doc.inverted_clip(handle), Some(after));
        }
        assert!(left_alone >= 2, "{left_alone}");
    }

    /// A corner given twice, as by a double click, is one.
    #[test]
    fn a_corner_drawn_twice_is_one() {
        let drawn = [
            [15.0, 2.0],
            [15.0, 8.0],
            [5.0, 8.0],
            [5.0, 8.0],
            [5.0, 2.0],
            [15.0, 2.0],
        ];
        let ring = inverted_ring(&drawn, EXTENTS);
        assert_eq!(ring.len(), 4 + 7, "{ring:?}");
        assert!(is_simple(&ring), "{ring:?}");
        assert_eq!(drawn_boundary(&drawn).len(), 4);
    }

    /// The slit of another program may run elsewhere.
    #[test]
    fn a_ring_of_another_make_stays_as_it_is() {
        let (mut doc, handle) = kept_before(&[[15.0, 2.0], [5.0, 8.0]]);
        let drawn = [Vector2::new(15.0, 2.0), Vector2::new(5.0, 8.0)];
        if let Some(ObjectType::SpatialFilter(filter)) = doc.objects.get_mut(&handle) {
            filter.boundary_points.rotate_left(2);
        }
        doc.set_inverted_clip(handle, &drawn).expect("a filter");
        let before = doc.inverted_clip(handle);
        mend_inverted_clips(&mut doc);
        assert_eq!(doc.inverted_clip(handle), before);

        // Clockwise, and first down around the block: a polygon as good as any.
        let drawn = [[5.0, 8.0], [15.0, 8.0], [15.0, 2.0], [5.0, 2.0]];
        let around = [
            [-1.0, 2.0],
            [-1.0, -1.0],
            [21.0, -1.0],
            [21.0, 11.0],
            [-1.0, 11.0],
            [-1.0, 2.1],
            [5.0, 2.1],
        ];
        let ring = [&drawn[..], &around[..]].concat();
        assert!(is_simple(&ring) && mended(&drawn, &ring).is_none());
    }
}
