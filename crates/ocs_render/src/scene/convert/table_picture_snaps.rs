//! Object snaps of a table drawn from its stored picture.
//!
//! The picture is a block of loose lines, one per cell edge or one through the
//! whole table, with the cells' texts between them. Taken one by one they offer
//! the ends, the middle and the text insertion points of each piece, none of
//! which says where the cells meet. The table offers the points where its
//! borders meet instead, as one drawn from its cells does; Nearest still finds
//! every point along them.

use crate::scene::model::wire_model::{SnapHint, WireModel};
use document::entities::table::Table;
use glam::DVec3;

/// One straight border: its place across the run, and the spans it covers.
type Border = (f64, Vec<(f64, f64)>);

/// Replace the snap points of the picture's `wires` by the border crossings.
pub(super) fn snap_to_borders(wires: &mut [WireModel], table: &Table) {
    let (origin, across, down) = crate::entities::table::grip_frame(table);
    let point = |wire: &WireModel, index: usize| -> Option<DVec3> {
        let high = wire.points[index];
        let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
        let point = DVec3::from_array(std::array::from_fn(|k| {
            f64::from(high[k]) + f64::from(low[k])
        }));
        point.is_finite().then_some(point)
    };
    // Letters drawn as strokes have no geometry to snap to; lines have.
    let drawn = |wire: &WireModel| {
        !wire.key_vertices.is_empty()
            || wire.tangent_from_points
            || !wire.tangent_geoms.is_empty()
    };

    let mut level: Vec<(f64, f64, f64)> = Vec::new();
    let mut upright: Vec<(f64, f64, f64)> = Vec::new();
    let mut extent = 0.0_f64;
    for wire in wires.iter().filter(|wire| drawn(wire)) {
        for index in 1..wire.points.len() {
            let (Some(a), Some(b)) = (point(wire, index - 1), point(wire, index)) else {
                continue;
            };
            let (a, b) = (a - origin, b - origin);
            let (ax, ay, bx, by) = (a.dot(across), a.dot(down), b.dot(across), b.dot(down));
            let (wide, high) = ((bx - ax).abs(), (by - ay).abs());
            let slack = 1e-6 * wide.max(high);
            if wide > high && high <= slack {
                level.push(((ay + by) * 0.5, ax.min(bx), ax.max(bx)));
            } else if high > wide && wide <= slack {
                upright.push(((ax + bx) * 0.5, ay.min(by), ay.max(by)));
            }
            extent = extent.max(ax.abs()).max(ay.abs()).max(bx.abs()).max(by.abs());
        }
    }
    if level.is_empty() && upright.is_empty() {
        return;
    }
    let slack = extent * 1e-6;
    let (level, upright) = (joined(level, slack), joined(upright, slack));

    let mut nodes: Vec<(f64, f64)> = Vec::new();
    for (y, spans) in &level {
        for (x, crossing) in &upright {
            if covers(spans, *x, slack) && covers(crossing, *y, slack) {
                nodes.push((*x, *y));
            }
        }
        // An end that meets no other border: the side of the table is hidden.
        for x in spans.iter().flat_map(|span| [span.0, span.1]) {
            if !meets(&upright, x, *y, slack) {
                nodes.push((x, *y));
            }
        }
    }
    for (x, spans) in &upright {
        for y in spans.iter().flat_map(|span| [span.0, span.1]) {
            if !meets(&level, y, *x, slack) {
                nodes.push((*x, y));
            }
        }
    }
    let mut nodes: Option<Vec<(DVec3, SnapHint)>> = Some(
        nodes
            .into_iter()
            .map(|(x, y)| (origin + across * x + down * y, SnapHint::Endpoint))
            .collect(),
    );
    for wire in wires {
        let border = drawn(wire);
        wire.clear_snap_pts();
        // The ends and middles are also read from these vertices.
        if !wire.key_vertices.is_empty() {
            wire.geom_mut().key_vertices.clear();
        }
        if border {
            if let Some(nodes) = nodes.take() {
                wire.set_snap_pts(nodes);
            }
        }
    }
}

/// The pieces on one line as one border, overlapping and touching spans joined.
fn joined(mut pieces: Vec<(f64, f64, f64)>, slack: f64) -> Vec<Border> {
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut borders: Vec<Border> = Vec::new();
    for (at, from, to) in pieces {
        match borders.last_mut() {
            Some((place, spans)) if at - *place <= slack => spans.push((from, to)),
            _ => borders.push((at, vec![(from, to)])),
        }
    }
    for (_, spans) in &mut borders {
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut whole: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
        for &(from, to) in spans.iter() {
            match whole.last_mut() {
                Some(last) if from <= last.1 + slack => last.1 = last.1.max(to),
                _ => whole.push((from, to)),
            }
        }
        *spans = whole;
    }
    borders
}

fn covers(spans: &[(f64, f64)], at: f64, slack: f64) -> bool {
    let after = spans.partition_point(|span| span.0 <= at + slack);
    after > 0 && at <= spans[after - 1].1 + slack
}

/// Whether a border of `others` standing at `place` passes `at`.
fn meets(others: &[Border], place: f64, at: f64, slack: f64) -> bool {
    let first = others.partition_point(|(other, _)| *other < place - slack);
    others[first..]
        .iter()
        .take_while(|(other, _)| *other <= place + slack)
        .any(|(_, spans)| covers(spans, at, slack))
}
