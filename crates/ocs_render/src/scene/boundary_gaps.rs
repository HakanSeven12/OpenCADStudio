//! The gaps that keep an area open: what a boundary pick that finds no closed
//! boundary can show the user.

use super::boundary::{face_curves, faces_around, segments_bounds, BoundarySource, WELD_TOLERANCE};
use document::Handle;
use ocs_geom::geom2d::{bounded_faces, contains, signed_area, Curve, Line, Tolerance};

/// How many loose ends, the nearest to the pick, are looked at. A drawing with
/// more has text or hatch lines around the pick, not a boundary with gaps.
const LOOSE_ENDS: usize = 400;

/// How many segment ends are read, the nearest to the pick. It bounds the time
/// of a search in a large drawing.
const ENDS_READ: usize = 20_000;

/// How many of them, meeting no other end, are tested against every object.
const ENDS_TESTED: usize = 2_000;

/// Above this many selected segments no gaps are looked for: a selection has
/// no point to search around, so each try reads all of them.
const SELECTED_SEGMENTS: usize = 20_000;

/// A gap longer than this part of the area's larger side is an open side, not
/// a gap: three sides of a square have none.
const LARGEST_PART: f64 = 0.5;

type Sources = rustc_hash::FxHashMap<Handle, BoundarySource>;
type Box2 = ([f64; 2], [f64; 2]);

/// A line that closes a gap, from a loose end to what it almost meets.
struct Bridge {
    line: Line,
    length: f64,
    /// Between two loose ends: the gap tolerance can close it.
    ends: bool,
}

/// The gaps that keep `point` out of a closed area: each a line across the
/// gap, the nearest to `point` first. Empty when no few short lines close an
/// area around it.
///
/// A gap runs from a loose end to another loose end, or to the object that the
/// end stops short of. The fewest, shortest gaps that close an area are found,
/// so an opening elsewhere is not reported. `tolerance` is the gap tolerance
/// of the pick: the gaps that it closes already are left out.
pub fn boundary_gaps_around(sources: &Sources, point: [f64; 2], tolerance: f64) -> Vec<Line> {
    let sources = by_source(sources);
    let innermost = |sources: &[&[Line]]| {
        faces_around(sources, point, tolerance)
            .into_iter()
            .filter(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)))
            .min_by(|a, b| signed_area(a).abs().total_cmp(&signed_area(b).abs()))
    };
    let bridges = bridges(&sources, point);
    let lines: Vec<Line> = bridges.iter().map(|bridge| bridge.line).collect();
    let with = |sources: &[&[Line]], count: usize| {
        let mut all = sources.to_vec();
        all.push(&lines[..count]);
        innermost(&all)
    };
    // The area with every gap closed says where to look: the searches that
    // follow read only what is around it, not the whole drawing.
    let Some(closed) = with(&sources, lines.len()) else {
        return Vec::new();
    };
    let (min, max) = ring_bounds(&closed);
    let margin = (max[0] - min[0]).max(max[1] - min[1]);
    let near: Vec<&[Line]> = sources
        .iter()
        .copied()
        .filter(|&segments| {
            segments_bounds(segments, margin).is_some_and(|bounds| boxes_meet(&bounds, &(min, max)))
        })
        .collect();
    let mut gaps = needed(&bridges, tolerance, |count| {
        with(&near, count).into_iter().collect()
    });
    let from_point = |line: &Line| distance(point, middle(line));
    gaps.sort_by(|a, b| from_point(a).total_cmp(&from_point(b)));
    gaps
}

/// The gaps that keep the selected objects from closing any area, as
/// [`boundary_gaps_around`], the shortest first.
pub fn boundary_gaps_among(sources: &Sources, selected: &[Handle]) -> Vec<Line> {
    let segments: Vec<&[Line]> = selected
        .iter()
        .filter_map(|handle| sources.get(handle))
        .map(|source| source.segments.as_slice())
        .collect();
    let all: Vec<Line> = segments.concat();
    if all.len() > SELECTED_SEGMENTS {
        return Vec::new();
    }
    let Some((min, max)) = segments_bounds(&all, 0.0) else {
        return Vec::new();
    };
    let centre = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let bridges = bridges(&segments, centre);
    // A selection has no gap tolerance.
    needed(&bridges, 0.0, |count| {
        let mut all = all.clone();
        all.extend(bridges[..count].iter().map(|bridge| bridge.line));
        bounded_faces(&all, Tolerance::new(WELD_TOLERANCE))
    })
}

fn by_source(sources: &Sources) -> Vec<&[Line]> {
    sources
        .values()
        .map(|source| source.segments.as_slice())
        .collect()
}

/// Of the bridges, the shortest first: those that the faces need. `faces`
/// gives the faces with the first `count` of them in place.
fn needed(
    bridges: &[Bridge],
    tolerance: f64,
    faces: impl Fn(usize) -> Vec<Vec<[f64; 2]>>,
) -> Vec<Line> {
    // More bridges never open an area again, so halve the count.
    let (mut open, mut closed) = (0, bridges.len());
    let mut found = faces(closed);
    if found.is_empty() {
        return Vec::new();
    }
    while closed - open > 1 {
        let count = open + (closed - open) / 2;
        let faces = faces(count);
        if faces.is_empty() {
            open = count;
        } else {
            closed = count;
            found = faces;
        }
    }
    let mut gaps = Vec::new();
    for ring in &found {
        let (min, max) = ring_bounds(ring);
        let side = (max[0] - min[0]).max(max[1] - min[1]);
        for bridge in &bridges[..closed] {
            if !on_ring(&bridge.line, ring) {
                continue;
            }
            if bridge.length > side * LARGEST_PART {
                return Vec::new();
            }
            if !(bridge.ends && bridge.length <= tolerance) && !gaps.contains(&bridge.line) {
                gaps.push(bridge.line);
            }
        }
    }
    gaps
}

/// The lines that would close a gap at each loose end near `point`, the
/// shortest first.
fn bridges(sources: &[&[Line]], point: [f64; 2]) -> Vec<Bridge> {
    let boxes: Vec<(Box2, &[Line])> = sources
        .iter()
        .filter_map(|&segments| Some((segments_bounds(segments, WELD_TOLERANCE)?, segments)))
        .collect();
    let loose = loose_ends(&boxes, point);
    // With so many loose ends, those looked at are close to the pick: leave out
    // what is far from them all.
    let reach = match loose.last() {
        Some(last) if loose.len() == LOOSE_ENDS => distance(point, last.at) * 2.0,
        _ => f64::INFINITY,
    };
    let near: Vec<usize> = (0..boxes.len())
        .filter(|&source| {
            let (min, max) = boxes[source].0;
            box_distance(point, min, max) <= reach
        })
        .collect();
    let mut bridges: Vec<Bridge> = Vec::new();
    let mut add = |start: [f64; 2], end: [f64; 2], ends: bool| {
        let length = distance(start, end);
        // Two ends facing each other each find the other.
        let same = |line: &Line| {
            let near = |a, b| distance(a, b) <= WELD_TOLERANCE;
            near(line.start, start) && near(line.end, end)
                || near(line.start, end) && near(line.end, start)
        };
        if length > WELD_TOLERANCE {
            match bridges.iter_mut().find(|bridge| same(&bridge.line)) {
                Some(bridge) => bridge.ends |= ends,
                None => bridges.push(Bridge {
                    line: Line { start, end },
                    length,
                    ends,
                }),
            }
        }
    };
    for (index, end) in loose.iter().enumerate() {
        // The two nearest loose ends: at an open wall the nearest is the other
        // face of the same wall, and the next is across the opening.
        let mut others: Vec<(f64, [f64; 2])> = loose
            .iter()
            .enumerate()
            .filter(|&(other, o)| {
                other != index && (o.source, o.segment) != (end.source, end.segment)
            })
            .map(|(_, o)| (distance(end.at, o.at), o.at))
            .collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, other) in others.iter().take(2) {
            add(end.at, other, true);
        }
        // The nearest point of another object, and the point straight ahead.
        let mut nearest: Option<(f64, [f64; 2])> = None;
        let mut ahead: Option<f64> = None;
        for &source in &near {
            let ((min, max), segments) = &boxes[source];
            let away = box_distance(end.at, *min, *max);
            let look = source != end.source && nearest.is_none_or(|(best, _)| away < best);
            if !look && ahead.is_some_and(|best| away > best) {
                continue;
            }
            for (segment, line) in segments.iter().enumerate() {
                if look {
                    let at = closest(line, end.at);
                    let d = distance(end.at, at);
                    if nearest.is_none_or(|(best, _)| d < best) {
                        nearest = Some((d, at));
                    }
                }
                if (source, segment) != (end.source, end.segment) {
                    if let Some(t) = ray_hit(end.at, end.direction, line) {
                        if ahead.is_none_or(|best| t < best) {
                            ahead = Some(t);
                        }
                    }
                }
            }
        }
        if let Some((_, at)) = nearest {
            add(end.at, at, false);
        }
        if let Some(t) = ahead {
            let [x, y] = end.at;
            add(
                end.at,
                [x + end.direction[0] * t, y + end.direction[1] * t],
                false,
            );
        }
    }
    bridges.sort_by(|a, b| a.length.total_cmp(&b.length));
    bridges
}

/// An end that nothing else meets.
struct LooseEnd {
    at: [f64; 2],
    /// The way its segment goes on past it.
    direction: [f64; 2],
    source: usize,
    segment: usize,
}

fn loose_ends(boxes: &[(Box2, &[Line])], point: [f64; 2]) -> Vec<LooseEnd> {
    let mut ends: Vec<(f64, usize, usize, bool)> = Vec::new();
    for (source, (_, segments)) in boxes.iter().enumerate() {
        for (segment, line) in segments.iter().enumerate() {
            if distance(line.start, line.end) > WELD_TOLERANCE {
                ends.push((distance(point, line.start), source, segment, true));
                ends.push((distance(point, line.end), source, segment, false));
            }
        }
    }
    let nearer = |a: &(f64, usize, usize, bool), b: &(f64, usize, usize, bool)| a.0.total_cmp(&b.0);
    if ends.len() > ENDS_READ {
        ends.select_nth_unstable_by(ENDS_READ, nearer);
        ends.truncate(ENDS_READ);
    }
    ends.sort_unstable_by(nearer);
    let mut ends: Vec<LooseEnd> = ends
        .into_iter()
        .map(|(_, source, segment, start)| {
            let line = boxes[source].1[segment];
            let (at, from) = if start {
                (line.start, line.end)
            } else {
                (line.end, line.start)
            };
            let length = distance(at, from);
            LooseEnd {
                at,
                direction: [(at[0] - from[0]) / length, (at[1] - from[1]) / length],
                source,
                segment,
            }
        })
        .collect();
    // Most ends meet another end: a count of the ends in each small cell finds
    // those without a search. The cells next to it catch a pair on an edge.
    let cell = |p: [f64; 2]| p.map(|v| (v / WELD_TOLERANCE).round() as i64);
    let mut cells: rustc_hash::FxHashMap<[i64; 2], u32> = Default::default();
    for end in &ends {
        *cells.entry(cell(end.at)).or_default() += 1;
    }
    ends.retain(|end| {
        let [x, y] = cell(end.at);
        (x - 1..=x + 1)
            .flat_map(|x| (y - 1..=y + 1).map(move |y| [x, y]))
            .filter_map(|key| cells.get(&key))
            .sum::<u32>()
            == 1
    });
    ends.truncate(ENDS_TESTED);
    // Only the objects around these ends can meet one of them.
    let around: Vec<[f64; 2]> = ends.iter().map(|end| end.at).collect();
    let around = ring_bounds(&around);
    let near: Vec<usize> = (0..boxes.len())
        .filter(|&source| boxes_meet(&boxes[source].0, &around))
        .collect();
    ends.into_iter()
        .filter(|end| {
            !near.iter().map(|&source| (source, &boxes[source])).any(
                |(source, ((min, max), segments))| {
                    box_distance(end.at, *min, *max) <= WELD_TOLERANCE
                        && segments.iter().enumerate().any(|(segment, line)| {
                            (source, segment) != (end.source, end.segment)
                                && distance(end.at, closest(line, end.at)) <= WELD_TOLERANCE
                        })
                },
            )
        })
        .take(LOOSE_ENDS)
        .collect()
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn middle(line: &Line) -> [f64; 2] {
    [0, 1].map(|k| (line.start[k] + line.end[k]) / 2.0)
}

fn boxes_meet(a: &Box2, b: &Box2) -> bool {
    (0..2).all(|k| a.0[k] <= b.1[k] && a.1[k] >= b.0[k])
}

fn box_distance(p: [f64; 2], min: [f64; 2], max: [f64; 2]) -> f64 {
    let [dx, dy] = [0, 1].map(|k| (min[k] - p[k]).max(p[k] - max[k]).max(0.0));
    dx.hypot(dy)
}

fn closest(line: &Line, p: [f64; 2]) -> [f64; 2] {
    ocs_geom::geom2d::closest_point(&Curve::Line(*line), p).point
}

/// How far along `direction` from `from` the ray meets `line`.
fn ray_hit(from: [f64; 2], direction: [f64; 2], line: &Line) -> Option<f64> {
    let along = [line.end[0] - line.start[0], line.end[1] - line.start[1]];
    let to = [line.start[0] - from[0], line.start[1] - from[1]];
    let turn = direction[0] * along[1] - direction[1] * along[0];
    if turn == 0.0 {
        return None;
    }
    let t = (to[0] * along[1] - to[1] * along[0]) / turn;
    let u = (to[0] * direction[1] - to[1] * direction[0]) / turn;
    (t > WELD_TOLERANCE && t.is_finite() && (0.0..=1.0).contains(&u)).then_some(t)
}

fn ring_bounds(ring: &[[f64; 2]]) -> Box2 {
    ring.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(min, max), p| {
            (
                [min[0].min(p[0]), min[1].min(p[1])],
                [max[0].max(p[0]), max[1].max(p[1])],
            )
        },
    )
}

/// Whether an edge of `ring` runs along `line` (the ring can hold a part of it
/// only, where another object crosses the gap).
fn on_ring(line: &Line, ring: &[[f64; 2]]) -> bool {
    let on = |p: [f64; 2]| distance(p, closest(line, p)) <= WELD_TOLERANCE * 4.0;
    (0..ring.len()).any(|k| on(ring[k]) && on(ring[(k + 1) % ring.len()]))
}

#[cfg(test)]
#[path = "boundary_gaps_tests.rs"]
mod tests;
