//! Gradings: the projected faces, their daylight edges and markers.

use super::*;

/// A grading draws its center marker where the record keeps its anchor,
/// with its cut style's Center Marker component, at the style's marker size
/// (measured: the cut style's marker, 2% of the screen across).
pub(super) fn grading(handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    let at = c3d::create::grading_anchor(document, Handle::new(handle))?;
    // ponytail: the site's container is found by a scan of the containers;
    // keep a grading → container index if drawings with many sites slow down.
    // From the container's references, so a site whose elements do not
    // read yet still draws its gradings' markers.
    let cut = document.objects.iter().find_map(|(h, o)| match o {
        ObjectType::Civil(a) if a.dxf_name.eq_ignore_ascii_case("AECC_FEATURE_STYLE") && a.decode().handles.contains(&handle) => {
            c3d::site_grading_styles(document, *h).into_iter().find(|g| g[0] == handle).map(|g| g[1])
        }
        _ => None,
    })?;
    let components = style_components(document, &[cut], "AECC_GRADING_STYLE", view);
    let style = component(document, components.as_deref(), GRADING_MARKER)?;
    let size = grading_marker_size(document, Handle::new(cut))?;
    out.markers.push(ProxyMarker { at, size, style });
    Some(())
}

/// The size grading style `style` draws its center marker at: a percentage
/// of the screen, a plotted size at the drawing's scale, or a fixed size.
/// The size is the marker's height; a percentage of the screen draws it
/// at 0.8 of that share of the view's height (measured: 2 %, 5 % and 10 %
/// draw 12, 30 and 60 pixels high in a view 752 pixels high, 10 % draws
/// 40 in one 497 high; a plotted 10 mm at 1:1000 and a fixed 10 m draw
/// 10 m high).
pub fn grading_marker_size(document: &document::Document, style: Handle) -> Option<MarkerSize> {
    let s = c3d::grading_style_settings(document, style)?;
    Some(match s.size_type {
        0 => MarkerSize::Screen((s.percent * 100.0 * 0.8) as f32),
        1 => MarkerSize::World(s.plotted * drawing_scale(document)),
        _ => MarkerSize::World(s.fixed),
    })
}

/// Plan component of a grading style that draws its center marker.
const GRADING_MARKER: usize = 0;

/// Plan components of a grading style that draw its daylight line and its
/// projection lines.
const GRADING_DAYLIGHT: usize = 1;
const GRADING_PROJECTION: usize = 2;

/// A site edge that is a grading's daylight line, drawn piece by piece by
/// the grading each piece belongs to.
///
/// A grading whose daylight line runs into another grading's (measured: one
/// graded across a pad's daylight line, v2) keeps a last face on the other
/// grading's daylight line, with its end (or start) projection: the pieces
/// beside a face that projection bounds are that grading's. The other
/// pieces are the grading whose face names no projection (a closed
/// footprint's); where its daylight line no longer closes, the pieces
/// before the first vertex after its start that lies on its footprint draw
/// no line (measured: the pad's south side between its corner and the point
/// its daylight meets the footprint, v2).
///
/// Each vertex's projection line is drawn by the grading of the piece
/// ending there, else of the piece starting there, else the closed
/// footprint's; a vertex another edge of the site passes through draws
/// none (the site keeps a projection edge there, or another grading's
/// daylight line crosses there).
pub(super) fn daylight_edge(document: &document::Document, topology: &c3d::Topology, index: usize, faces: &[c3d::SiteGrading], points: &[[f64; 3]], view: ViewDirection, out: &mut Decoded) {
    let vertices = topology.edges[index].as_slice();
    let edge = topology.edge_ids[index];
    let n = vertices.len();
    if n < 2 {
        return;
    }
    let daylight: Vec<&c3d::SiteGrading> = faces.iter().filter(|g| g.daylight_edge == edge).collect();
    let closed = daylight.iter().copied().find(|g| g.start_edge == 0 && g.end_edge == 0);
    // The faces each projection edge's segments lie beside.
    let beside = |id: i32| -> Vec<i32> {
        topology
            .edge_ids
            .iter()
            .position(|e| *e == id)
            .map(|i| topology.edges[i].iter().flat_map(|v| [v.faces.0, v.faces.1]).filter(|f| *f > 1).collect())
            .unwrap_or_default()
    };
    let bounded: Vec<(&c3d::SiteGrading, Vec<i32>)> = daylight
        .iter()
        .copied()
        .filter(|g| daylight.iter().any(|o| o.grading != g.grading))
        .filter(|g| g.start_edge != 0 || g.end_edge != 0)
        .map(|g| (g, [g.start_edge, g.end_edge].into_iter().filter(|e| *e != 0).flat_map(beside).collect()))
        .collect();
    // Where a closed footprint's daylight line no longer closes, its line
    // begins at its first vertex on the footprint after the start.
    let begin = match closed {
        Some(g) if vertices[0].node != vertices[n - 1].node => {
            let footprint: Vec<i32> = topology.edge_ids.iter().position(|e| *e == g.footprint_edge).map(|i| topology.edges[i].iter().map(|v| v.node).collect()).unwrap_or_default();
            (1..n).find(|k| footprint.contains(&vertices[*k].node)).unwrap_or(0)
        }
        _ => 0,
    };
    let owner = |k: usize| -> Option<&c3d::SiteGrading> {
        let (a, b) = vertices[k].faces;
        if let Some((g, _)) = bounded.iter().find(|(_, f)| f.contains(&a) || f.contains(&b)) {
            return Some(*g);
        }
        if k < begin {
            return None;
        }
        closed.or(daylight.first().copied())
    };
    let owners: Vec<Option<&c3d::SiteGrading>> = (0..n - 1).map(owner).collect();
    // Each vertex's index among the points (an arc's points come between;
    // an arc's first point is worked out, a hair off its vertex).
    let mut at = Vec::with_capacity(n);
    let mut j = 0;
    for v in vertices {
        let tolerance = 1e-9 * (1.0 + v.point.x.abs().max(v.point.y.abs()));
        while j + 1 < points.len() && (points[j][0] - v.point.x).hypot(points[j][1] - v.point.y) > tolerance {
            j += 1;
        }
        at.push(j);
    }
    // Nodes other edges pass through.
    let shared: std::collections::HashSet<i32> = topology.edges.iter().enumerate().filter(|(i, _)| *i != index).flat_map(|(_, e)| e.iter().map(|v| v.node)).collect();
    let mut drawn: Vec<*const c3d::SiteGrading> = Vec::new();
    for g in owners.iter().flatten().copied().chain(closed) {
        if drawn.contains(&(g as *const _)) {
            continue;
        }
        drawn.push(g as *const _);
        let emit: Vec<bool> = (0..n)
            .map(|k| {
                let by = (k > 0).then(|| owners[k - 1]).flatten().or_else(|| owners.get(k).copied().flatten()).or(closed);
                by.is_some_and(|b| std::ptr::eq(b, g)) && !shared.contains(&vertices[k].node)
            })
            .collect();
        let mut runs: Vec<&[[f64; 3]]> = Vec::new();
        let mut k = 0;
        while k + 1 < n {
            if !owners[k].is_some_and(|o| std::ptr::eq(o, g)) {
                k += 1;
                continue;
            }
            let start = k;
            while k + 1 < n && owners[k].is_some_and(|o| std::ptr::eq(o, g)) {
                k += 1;
            }
            runs.push(&points[at[start]..=at[k]]);
        }
        grading_edge(document, topology, g, Some((vertices, &emit)), &runs, view, out);
    }
}

/// A grading's daylight line or projection line in its site, drawn by the
/// grading's styles: each piece standing above the grading's footprint
/// (cut) with the cut style's Daylight Line or Projection Lines component,
/// each piece below it (fill) with the fill style's; a grading with one
/// style draws both with it. A piece is a segment, classed by its two ends'
/// heights over the footprint's nearest point in plan.
///
/// A daylight line (`daylight` holds its vertices, and which of them are
/// this grading's) also draws the projection lines the site keeps no edge
/// for: from each of its vertices that is not inside a run of arcs to the
/// nearest point of the footprint, where the two are apart (measured: at a
/// pad's corners, from the corner to both ends of the daylight's corner
/// arc); from the offsets' meeting point on the inside of a corner, to the
/// corner. `runs` are the pieces of the line this grading draws.
pub(super) fn grading_edge(document: &document::Document, topology: &c3d::Topology, g: &c3d::SiteGrading, daylight: Option<(&[c3d::TopologyVertex], &[bool])>, runs: &[&[[f64; 3]]], view: ViewDirection, out: &mut Decoded) {
    let footprint: Vec<[f64; 3]> = topology
        .edge_ids
        .iter()
        .position(|id| *id == g.footprint_edge)
        .map(|i| topology.edge_points(i).into_iter().map(|p| [p.x, p.y, p.z]).collect())
        .unwrap_or_default();
    // Each footprint segment's point nearest `p` in plan, and its distance.
    let near_each = |p: &[f64; 3]| -> Vec<([f64; 3], f64)> {
        footprint
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx * dx + dy * dy;
                let t = if len > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
                let q = [a[0] + t * dx, a[1] + t * dy, a[2] + t * (b[2] - a[2])];
                (q, (p[0] - q[0]).hypot(p[1] - q[1]))
            })
            .collect()
    };
    // The footprint's point nearest `p` in plan, and its distance.
    let nearest = |p: &[f64; 3]| near_each(p).into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
    // Where a projection line from daylight vertex `p` meets the
    // footprint: its nearest point, but the corner itself for a point as
    // near the two segments that meet there (the offsets' meeting point on
    // the inside of a corner: its line halves the corner's angle).
    let foot = |p: &[f64; 3]| -> Option<([f64; 3], f64)> {
        let each = near_each(p);
        let (k, &(q, d)) = each.iter().enumerate().min_by(|a, b| a.1 .1.total_cmp(&b.1 .1))?;
        let same = |j: usize| each.get(j).is_some_and(|e| (e.1 - d).abs() <= 1e-6 * d.max(1.0));
        let corner = if k + 1 < each.len() && same(k + 1) {
            Some(footprint[k + 1])
        } else if k > 0 && same(k - 1) {
            Some(footprint[k])
        } else if footprint.len() > 2 && footprint[0] == footprint[footprint.len() - 1] && ((k == 0 && same(each.len() - 1)) || (k + 1 == each.len() && same(0))) {
            // A closed footprint's corner where it begins and ends.
            Some(footprint[0])
        } else {
            None
        };
        Some(corner.map_or((q, d), |c| (c, (p[0] - c[0]).hypot(p[1] - c[1]))))
    };
    let rise = |p: &[f64; 3]| nearest(p).map_or(0.0, |(q, _)| p[2] - q[2]);
    let look = |cut: bool, index: usize| {
        let style = if cut || g.fill_style.value() == 0 { g.cut_style } else { g.fill_style };
        let components = style_components(document, &[style.value()], "AECC_GRADING_STYLE", view);
        component(document, components.as_deref(), index)
    };
    let line = if daylight.is_some() { GRADING_DAYLIGHT } else { GRADING_PROJECTION };
    if let Some((vertices, emit)) = daylight {
        let n = vertices.len();
        for (k, v) in vertices.iter().enumerate().filter(|(k, _)| emit[*k]) {
            // The segment ending here is an arc, and so is the one starting here.
            let inside = k > 0 && k + 1 < n && vertices[k - 1].bulge != 0.0 && v.bulge != 0.0;
            // A closed line's last vertex is its first.
            if k + 1 == n && k > 0 && vertices[0].point == v.point {
                continue;
            }
            let p = [v.point.x, v.point.y, v.z];
            match foot(&p) {
                Some((q, d)) if !inside && d > 1e-6 => styled(out, look(p[2] > q[2], GRADING_PROJECTION), vec![q, p]),
                _ => {}
            }
        }
    }
    for points in runs {
        let mut run: Vec<[f64; 3]> = Vec::new();
        let mut side = None;
        for w in points.windows(2) {
            let cut = rise(&w[0]) + rise(&w[1]) > 0.0;
            if side != Some(cut) {
                if let Some(s) = side {
                    styled(out, look(s, line), std::mem::take(&mut run));
                }
                run = vec![w[0]];
                side = Some(cut);
            }
            run.push(w[1]);
        }
        if let Some(s) = side {
            styled(out, look(s, line), run);
        }
    }
}
