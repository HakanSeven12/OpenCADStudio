//! The budget of live intersections and the segments they are tested on.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct IndexedSegment {
    pub(super) wire: u32,
    pub(super) a: DVec3,
    pub(super) b: DVec3,
}

impl IndexedSegment {
    pub(super) fn min_x(self) -> f64 {
        self.a.x.min(self.b.x)
    }

    pub(super) fn max_x(self) -> f64 {
        self.a.x.max(self.b.x)
    }

    pub(super) fn min_y(self) -> f64 {
        self.a.y.min(self.b.y)
    }

    pub(super) fn max_y(self) -> f64 {
        self.a.y.max(self.b.y)
    }
}

pub(crate) const LIVE_INTERSECTION_MAX_WIRES: usize = 48;

pub(super) fn live_intersection_fits<'a>(
    wires: impl Iterator<Item = &'a WireModel>,
    indexed_segments: Option<usize>,
) -> bool {
    const MAX_SEGMENTS: usize = 64;
    const MAX_TANGENT_GEOMETRIES: usize = 48;
    const MAX_KEY_VERTICES: usize = 256;
    let mut segments = indexed_segments.unwrap_or(0);
    let mut tangent_geometries = 0;
    let mut key_vertices = 0;
    for wire in wires {
        if indexed_segments.is_none() {
            segments += wire.points.len().saturating_sub(1);
        }
        tangent_geometries += wire.tangent_geoms.len().max(usize::from(wire.tangent_from_points));
        key_vertices += wire.key_vertices.len();
        if segments > MAX_SEGMENTS
            || tangent_geometries > MAX_TANGENT_GEOMETRIES
            || key_vertices > MAX_KEY_VERTICES
        {
            return false;
        }
    }
    segments <= MAX_SEGMENTS
}

pub(super) const MAX_INDEXED_PAIRWISE_WORK: usize = 500_000;

thread_local! {
    // The fused sweeps buffer their accepted hits so an over-budget sweep can
    // discard them wholesale (matching the old counting pass's bail). Keeping
    // the buffer alive across `snap` calls — rather than allocating per call —
    // leaves its pages mapped and avoids recurring page-fault stalls. The
    // initializer is already wrapped in `const {}`; the allow silences a
    // `missing_const_for_thread_local` false positive on this shape.
    #[allow(clippy::missing_const_for_thread_local)]
    pub(super) static SWEEP_PENDING: std::cell::RefCell<Vec<(DVec3, Point, u32, u32)>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

pub(super) fn has_exact_curve(wire: &WireModel) -> bool {
    wire.tangent_geoms
        .iter()
        .any(|geom| !matches!(geom, TangentGeom::Line { .. }))
}

/// Temporary plan-view candidates for an unindexed source. A wire can
/// contribute to an exact curve pair even if none of its chords are close.
pub(super) fn plan_intersection_segments<'a>(
    wires: &[&'a WireModel],
    cursor: DVec3,
    radius: f64,
    limit: usize,
) -> Option<(Vec<&'a WireModel>, Vec<IndexedSegment>)> {
    let mut near = Vec::new();
    let mut segments = Vec::new();
    for &wire in wires {
        let start = segments.len();
        for i in 1..wire.points.len() {
            let a = wp_f64(wire, i - 1);
            let b = wp_f64(wire, i);
            if !a.is_finite()
                || !b.is_finite()
                || a.x.min(b.x) > cursor.x + radius
                || a.x.max(b.x) < cursor.x - radius
                || a.y.min(b.y) > cursor.y + radius
                || a.y.max(b.y) < cursor.y - radius
            {
                continue;
            }
            if segments.len() == limit {
                return None;
            }
            segments.push(IndexedSegment {
                wire: near.len() as u32,
                a,
                b,
            });
        }
        if segments.len() != start || has_exact_curve(wire) {
            if near.len() == limit {
                return None;
            }
            near.push(wire);
        }
    }
    Some((near, segments))
}

pub(super) fn indexed_segments<W: WireSource + ?Sized>(wires: &W) -> Option<Vec<IndexedSegment>> {
    let refs = wires.segments()?;
    Some(
        refs.iter()
            .filter_map(|seg| {
                let wire = wires.source_wire(seg.wire)?;
                let start = seg.start as usize;
                // A POINT's glyph is picked, never snapped: it offers a Node only.
                if start + 1 >= wire.points.len() || wire.is_node_marker() {
                    return None;
                }
                let a = wp_f64(wire, start);
                let b = wp_f64(wire, start + 1);
                (a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite())
                    .then_some(IndexedSegment {
                        wire: seg.wire,
                        a,
                        b,
                    })
            })
            .collect(),
    )
}
