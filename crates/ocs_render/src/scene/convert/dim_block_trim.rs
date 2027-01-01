//! A dimension drawn from its stored picture block (`*D`, as a file brings it)
//! keeps the block's lines, and those run to the arrow tips. Selected, a filled
//! arrowhead is see-through, so the line shows through it. The same rule as
//! the rebuilt geometry applies here: a line that ends at a filled arrowhead's
//! tip and runs back through its body stops at the arrow's base.

use crate::scene::model::wire_model::WireModel;
use glam::DVec3;

/// A filled arrowhead found in the block's fills: its tip and the middle of
/// its base, in world coordinates.
struct Arrow {
    tip: DVec3,
    base: DVec3,
    /// The two base corners: the arrowhead's own outline runs to them.
    corners: [DVec3; 2],
}

fn join(high: [f32; 3], low: Option<[f32; 3]>) -> DVec3 {
    let low = low.unwrap_or([0.0; 3]);
    DVec3::new(
        high[0] as f64 + low[0] as f64,
        high[1] as f64 + low[1] as f64,
        high[2] as f64 + low[2] as f64,
    )
}

/// A slim triangle is an arrowhead: its tip is the corner opposite the
/// shortest side, which is clearly shorter than the other two.
fn arrow_of(corners: [DVec3; 3]) -> Option<Arrow> {
    let side = |i: usize| (corners[(i + 1) % 3] - corners[(i + 2) % 3]).length();
    let sides = [side(0), side(1), side(2)];
    let short = (0..3).min_by(|a, b| sides[*a].total_cmp(&sides[*b]))?;
    let others = [sides[(short + 1) % 3], sides[(short + 2) % 3]];
    if sides[short] <= 1e-12 || sides[short] > 0.75 * others[0].min(others[1]) {
        return None;
    }
    let tip = corners[short];
    let base = (corners[(short + 1) % 3] + corners[(short + 2) % 3]) * 0.5;
    let pair = [corners[(short + 1) % 3], corners[(short + 2) % 3]];
    ((base - tip).length() > 1e-12).then_some(Arrow { tip, base, corners: pair })
}

fn arrows(wires: &[WireModel]) -> Vec<Arrow> {
    let mut found = Vec::new();
    for wire in wires {
        let tris = &wire.fill_tris;
        let low = &wire.fill_tris_low;
        for (t, tri) in tris.as_chunks::<3>().0.iter().enumerate() {
            let corner = |k: usize| join(tri[k], low.get(t * 3 + k).copied());
            if let Some(arrow) = arrow_of([corner(0), corner(1), corner(2)]) {
                found.push(arrow);
            }
        }
    }
    found
}

/// The base to cut a run end `p` (next point `q`) at, if it starts at an
/// arrow's tip and runs back through the arrow's body past its base.
/// The cut for one arrow: a line leaves the tip along the arrow and is
/// followed, span by span (a stored arc comes as separate chords that share
/// their ends), to where it crosses the arrow's base. A straight line is cut
/// at the base itself, a curve where its chord crosses the base line. The
/// arrowhead's own outline (tip to a base corner) is left alone. Returns the
/// point indices to move and where to.
fn cut_for(points: &[DVec3], spans: &[(usize, usize)], arrow: &Arrow) -> Option<(Vec<usize>, DVec3)> {
    let body = arrow.base - arrow.tip;
    let len = body.length();
    if len <= 1e-12 {
        return None;
    }
    let dir = body / len;
    let eps = len * 1e-3;
    let near = |p: DVec3, q: DVec3| (p - q).length() <= eps;
    // The span leaving the tip along the arrow.
    let (mut from, mut to, mut used) = spans.iter().enumerate().find_map(|(k, &(i, j))| {
        let (from, to) = if near(points[i], arrow.tip) {
            (i, j)
        } else if near(points[j], arrow.tip) {
            (j, i)
        } else {
            return None;
        };
        let run = points[to] - points[from];
        let ok = run.length() > eps
            && run.dot(dir) >= 0.95 * run.length()
            && !arrow.corners.iter().any(|c| near(points[to], *c));
        ok.then_some((from, to, k))
    })?;
    let first = points[to] - points[from];
    let mut moved = Vec::new();
    let mut before = (points[from] - arrow.tip).dot(dir);
    for _ in 0..spans.len() {
        let along = (points[to] - arrow.tip).dot(dir);
        if along < before - len * 1e-6 {
            return None;
        }
        if along >= len {
            if moved.is_empty() && along <= len * (1.0 + 1e-6) {
                return None; // ends at the base already
            }
            let (p, q) = (points[from], points[to]);
            // Where the span crosses the arrow's back edge: a curve's chord
            // leaves the tip a little off the axis and is cut there, not at
            // the base's middle (it would bend there). A line on the axis
            // ends at the base itself.
            let t = ((len - before) / (along - before)).clamp(0.0, 1.0);
            let cross = p + (q - p) * t;
            let cut = if (cross - arrow.base).length() <= len * 1e-3 { arrow.base } else { cross };
            if (cut - arrow.base).length() > len * 0.35 {
                return None;
            }
            moved.push(from);
            return Some((moved, cut));
        }
        // The span lies under the arrow: it goes to the cut, then the walk
        // goes on to the span that continues from its far end.
        moved.push(from);
        moved.push(to);
        before = along;
        let at = points[to];
        let next = spans.iter().enumerate().find_map(|(k, &(i, j))| {
            if k == used {
                return None;
            }
            if near(points[i], at) && !moved.contains(&j) {
                Some((k, i, j))
            } else if near(points[j], at) && !moved.contains(&i) {
                Some((k, j, i))
            } else {
                None
            }
        });
        let Some((k, next_from, next_to)) = next else {
            // The curve ends under the arrow (a short arc cut for its text):
            // all of it is hidden there. A short straight line on the
            // arrow's axis is kept; an arc's chord leaves the tip at an angle.
            let off = (first - dir * first.dot(dir)).length();
            let curved = moved.len() >= 4 || off > 1e-3 * first.length();
            return curved.then_some((moved, arrow.base));
        };
        used = k;
        from = next_from;
        to = next_to;
    }
    None
}

pub fn trim_block_lines_at_arrow_bases(wires: &mut [WireModel]) {
    if crate::display::dim_geom::keeps_lines_to_tip() {
        return;
    }
    let arrows = arrows(wires);
    if arrows.is_empty() {
        return;
    }
    for wire in wires.iter_mut() {
        if wire.points.len() < 2 {
            continue;
        }
        let mut cuts: Vec<(usize, DVec3)> = Vec::new();
        {
            let n = wire.points.len();
            let mut points: Vec<DVec3> = (0..n).map(|i| join(wire.points[i], wire.points_low.get(i))).collect();
            let spans: Vec<(usize, usize)> = (1..n)
                .filter(|&i| !wire.points[i - 1][0].is_nan() && !wire.points[i][0].is_nan())
                .map(|i| (i - 1, i))
                .collect();
            // More than one line can leave a tip (an arc split for its text,
            // or run on past arrows drawn outside); each cut moves its points
            // off the tip.
            for arrow in &arrows {
                for _ in 0..4 {
                    let Some((moved, cut)) = cut_for(&points, &spans, arrow) else { break };
                    for &index in &moved {
                        points[index] = cut;
                    }
                    cuts.extend(moved.into_iter().map(|index| (index, cut)));
                }
            }
        }
        if cuts.is_empty() {
            continue;
        }
        let geom = wire.geom_mut();
        let n = geom.points.len();
        let had_low = !geom.points_low.is_empty();
        for (index, base) in cuts {
            let (hx, lx) = WireModel::split_ds(base.x);
            let (hy, ly) = WireModel::split_ds(base.y);
            let (hz, lz) = WireModel::split_ds(base.z);
            geom.points[index] = [hx, hy, hz];
            if had_low || lx != 0.0 || ly != 0.0 || lz != 0.0 {
                let low = geom.points_low.dense_mut();
                if low.len() < n {
                    low.resize(n, [0.0; 3]);
                }
                low[index] = [lx, ly, lz];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Dimension, DimensionLinear};
    use document::types::Vector3;
    use document::{Document, EntityType};
    use std::collections::HashSet;

    fn tessellate(document: &Document, handle: document::Handle) -> Vec<WireModel> {
        let entity = document.get_entity(handle).unwrap().clone();
        crate::scene::tessellate_entity(
            document,
            &HashSet::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            &entity,
            None,
            None,
            None,
            None,
            &HashSet::default(), Default::default(),
        )
    }

    /// Every line point of the wires, as world segments.
    fn segments(wires: &[WireModel]) -> Vec<(DVec3, DVec3)> {
        let mut out = Vec::new();
        for wire in wires {
            for i in 1..wire.points.len() {
                if wire.points[i - 1][0].is_nan() || wire.points[i][0].is_nan() {
                    continue;
                }
                out.push((
                    join(wire.points[i - 1], wire.points_low.get(i - 1)),
                    join(wire.points[i], wire.points_low.get(i)),
                ));
            }
        }
        out
    }

    fn runs_inside(segment: (DVec3, DVec3), arrow: &Arrow) -> bool {
        let axis = arrow.base - arrow.tip;
        let len = axis.length();
        let dir = axis / len;
        [segment.0, segment.1].iter().any(|p| {
            let along = (*p - arrow.tip).dot(dir);
            let off = (*p - arrow.tip - dir * along).length();
            along < len * 0.99 && along > -len * 0.01 && off < len * 0.01
        }) && (segment.1 - segment.0).normalize().dot(dir).abs() > 0.999
    }

    fn check(origin: Vector3) {
        let mut document = Document::new();
        let p = |x: f64, y: f64| Vector3::new(origin.x + x, origin.y + y, 0.0);
        let mut dim = DimensionLinear::new(p(0.0, 0.0), p(100.0, 0.0));
        dim.definition_point = p(100.0, 20.0);
        dim.base.text_middle_point = p(50.0, 20.0);
        let handle = document
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
            .unwrap();
        // A stored picture block, as a file brings it: its lines run to the tips.
        crate::scene::explode::bake_dimension_blocks(&mut document);
        let block_name = match document.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        assert!(document.block_records.get(&block_name).is_some(), "baked *D block");
        let wires = tessellate(&document, handle);
        let arrows = arrows(&wires);
        assert_eq!(arrows.len(), 2, "two filled arrowheads in the block");
        let lines = segments(&wires);
        assert!(!lines.is_empty(), "the block draws lines");
        for arrow in &arrows {
            for s in &lines {
                assert!(
                    !runs_inside(*s, arrow),
                    "line {s:?} runs under the arrow at {:?}",
                    arrow.tip
                );
            }
        }
        // The dimension line still reaches both arrow bases.
        for arrow in &arrows {
            assert!(
                lines.iter().any(|s| (s.0 - arrow.base).length() < 1e-6
                    || (s.1 - arrow.base).length() < 1e-6),
                "a line ends at the base {:?}",
                arrow.base
            );
        }
    }

    /// An angular dimension's stored arc (short chords) stops at the base of
    /// each arrowhead instead of running on to the tip.
    #[test]
    fn a_stored_angular_dimension_arc_stops_at_the_arrow_base() {
        use document::entities::DimensionAngular3Pt;
        for origin in [Vector3::ZERO, Vector3::new(500_000.0, 4_800_000.0, 0.0)] {
            let mut document = Document::new();
            let p = |x: f64, y: f64| Vector3::new(origin.x + x, origin.y + y, 0.0);
            let (s, c) = 45f64.to_radians().sin_cos();
            let dim = DimensionAngular3Pt {
                angle_vertex: p(0.0, 0.0),
                // A small arc: its chords are shorter than the arrows.
                first_point: p(4.0, 0.0),
                second_point: p(0.0, 4.0),
                definition_point: p(2.0 * c, 2.0 * s),
                ..Default::default()
            };
            let handle = document
                .add_entity(EntityType::Dimension(Box::new(Dimension::Angular3Pt(dim))))
                .unwrap();
            crate::scene::explode::bake_dimension_blocks(&mut document);
            let wires = tessellate(&document, handle);
            let arrows = arrows(&wires);
            assert_eq!(arrows.len(), 2, "two filled arrowheads in the block");
            let lines = segments(&wires);
            for arrow in &arrows {
                let axis = arrow.base - arrow.tip;
                let len = axis.length();
                let dir = axis / len;
                for s in &lines {
                    // Extension lines meet the tip across the arrow: only
                    // runs along it count.
                    let run = s.1 - s.0;
                    if run.length() <= 1e-12 || run.dot(dir).abs() < 0.5 * run.length() {
                        continue;
                    }
                    // The arrowhead's own outline stays within it.
                    if (s.0 - arrow.tip).length() < len * 1.1 && (s.1 - arrow.tip).length() < len * 1.1 {
                        continue;
                    }
                    for q in [s.0, s.1] {
                        let along = (q - arrow.tip).dot(dir);
                        let off = (q - arrow.tip - dir * along).length();
                        assert!(
                            !(along < len * 0.97 && along > -len * 0.01 && off < len * 0.2),
                            "the arc has a point {q:?} under the arrow at {:?}",
                            arrow.tip
                        );
                    }
                }
                assert!(
                    lines.iter().any(|s| [s.0, s.1].iter().any(|q| (*q - arrow.base).length() < len * 0.05)),
                    "the arc reaches the base {:?}",
                    arrow.base
                );
            }
        }
    }

    #[test]
    fn a_stored_dimension_block_line_stops_at_the_arrow_base() {
        check(Vector3::ZERO);
    }

    #[test]
    fn a_stored_dimension_block_line_stops_at_the_arrow_base_far_from_the_origin() {
        check(Vector3::new(500_000.0, 4_800_000.0, 0.0));
    }
}
#[cfg(test)]
mod angular_arc_tests {
    use super::*;
    use document::entities::{Dimension, DimensionAngular2Ln, DimensionAngular3Pt};
    use document::types::Vector3;
    use document::{Document, EntityType};
    use std::collections::HashSet;

    /// Well inside a filled arrowhead: past its tip, short of its base and
    /// clear of its outline edges.
    fn under(p: DVec3, a: &Arrow) -> bool {
        let axis = a.base - a.tip;
        let len = axis.length();
        let dir = axis / len;
        let along = (p - a.tip).dot(dir);
        let half = (a.corners[0] - a.base).length();
        let off = (p - a.tip - dir * along).length();
        along > len * 0.05 && along < len * 0.95 && off < half * along / len * 0.9
    }

    fn angular(r: f64, sweep: f64, two_lines: bool) -> Dimension {
        let (s, c) = sweep.to_radians().sin_cos();
        let (hs, hc) = (sweep / 2.0).to_radians().sin_cos();
        if two_lines {
            let mut d = DimensionAngular2Ln {
                second_point: Vector3::new(2.0 * r, 0.0, 0.0),
                definition_point: Vector3::new(2.0 * r * c, 2.0 * r * s, 0.0),
                dimension_arc: Vector3::new(r * hc, r * hs, 0.0),
                ..Default::default()
            };
            d.base.definition_point = d.definition_point;
            d.base.text_middle_point = d.dimension_arc;
            Dimension::Angular2Ln(d)
        } else {
            let mut d = DimensionAngular3Pt {
                first_point: Vector3::new(2.0 * r, 0.0, 0.0),
                second_point: Vector3::new(2.0 * r * c, 2.0 * r * s, 0.0),
                definition_point: Vector3::new(r * hc, r * hs, 0.0),
                ..Default::default()
            };
            // The text on the arc, as the command places it.
            d.base.text_middle_point = d.definition_point;
            Dimension::Angular3Pt(d)
        }
    }

    /// The radius of the dimension's arc about its vertex (the origin here).
    fn arc_radius(document: &Document, h: document::Handle) -> f64 {
        match document.get_entity(h) {
            Some(EntityType::Dimension(d)) => match d.as_ref() {
                Dimension::Angular3Pt(d) => {
                    let p = d.definition_point;
                    (p.x * p.x + p.y * p.y).sqrt()
                }
                Dimension::Angular2Ln(d) => {
                    let p = d.dimension_arc;
                    (p.x * p.x + p.y * p.y).sqrt()
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }

    /// No arc point lies under an arrowhead, whatever the arc's size against
    /// the arrows: drawn by OCS (its arc comes as one run per chord) or from
    /// a stored block, with the arc split for its text or run on past arrows
    /// drawn outside (two lines then leave the same tip).
    #[test]
    fn an_angular_arc_never_runs_under_its_arrows() {
        for stored in [false, true] {
            for two_lines in [false, true] {
                for r in [0.5f64, 1.0, 2.0, 5.0, 20.0, 100.0, 1000.0] {
                    for sweep in [10f64, 30.0, 55.0, 90.0, 150.0] {
                        let mut document = Document::new();
                        let dim = angular(r, sweep, two_lines);
                        let h = document.add_entity(EntityType::Dimension(Box::new(dim))).unwrap();
                        if stored {
                            crate::scene::explode::bake_dimension_blocks(&mut document);
                        }
                        let e = document.get_entity(h).unwrap().clone();
                        let wires = crate::scene::tessellate_entity(
                            &document, &HashSet::default(), None, [0.0, 0.0, 0.0, 1.0], 1.0,
                            None, &e, None, None, None, None, &HashSet::default(), Default::default(),
                        );
                        let arrows = arrows(&wires);
                        assert_eq!(arrows.len(), 2, "stored {stored} 2-line {two_lines} r {r} sweep {sweep}");
                        for w in &wires {
                            for i in 0..w.points.len() {
                                if w.points[i][0].is_nan() {
                                    continue;
                                }
                                let p = join(w.points[i], w.points_low.get(i));
                                assert!(
                                    !arrows.iter().any(|a| under(p, a)),
                                    "point {p:?} under an arrow: stored {stored} 2-line {two_lines} r {r} sweep {sweep}"
                                );
                                // Where the arc leaves an arrow it is cut on
                                // the arc, where it crosses the arrow's back
                                // edge, not bent to the base's middle.
                                let radius = arc_radius(&document, h);
                                let shows = |k: usize| {
                                    k < w.points.len()
                                        && !w.points[k][0].is_nan()
                                        && (join(w.points[k], w.points_low.get(k)) - p).length() > 1e-9
                                };
                                let visible = shows(i + 1) || (i > 0 && shows(i - 1));
                                for a in arrows.iter().filter(|_| visible) {
                                    let axis = a.base - a.tip;
                                    let len = axis.length();
                                    let along = (p - a.tip).dot(axis / len);
                                    let off = (p - a.tip - axis / len * along).length();
                                    let half = (a.corners[0] - a.base).length();
                                    if (along - len).abs() > len * 1e-3 || off > half * 1.2 {
                                        continue;
                                    }
                                    if a.corners.iter().any(|c| (p - *c).length() <= len * 1e-3) {
                                        continue;
                                    }
                                    // A chord lies inside its circle by at most its sagitta.
                                    let sag = radius * (1.0 - (0.5 / 20.0f64).cos()) * 1.5 + radius * 1e-6;
                                    let miss = (p.truncate().length() - radius).abs();
                                    assert!(
                                        miss <= sag,
                                        "cut {p:?} is {miss} off the arc (r {radius}) at an arrow base: stored {stored} 2-line {two_lines} r {r} sweep {sweep}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
