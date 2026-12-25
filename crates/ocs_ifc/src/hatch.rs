//! Optional solid cut poché (`Hatch`) generation from closed `IFC-CUT` loops.
//!
//! Groups `IFC-CUT` line segments by their IFC source element (`step_id` from
//! `OPENAEC_IFC_SOURCE` XDATA), welds endpoints within a caller-supplied
//! tolerance, prunes dangling spurs, extracts closed simple loops (including
//! interior holes/islands), and emits one solid `Hatch` per element with closed
//! cut geometry. Open or non-watertight cuts are skipped cleanly without
//! inventing edges.

use std::collections::{BTreeMap, HashMap, HashSet};

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
use document::types::Vector2;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::EntityType;

use crate::{source, CUT_HATCH_LAYER, CUT_LAYER};

struct ElementBucket {
    ifc_type: String,
    global_id: String,
    header_values: Vec<String>,
    segments: Vec<([f64; 2], [f64; 2])>,
    elevation: f64,
}

/// Build solid `Hatch` entities for all closed `IFC-CUT` loops in `entities`.
///
/// `tolerance` is the endpoint welding tolerance in the same coordinate units
/// as `entities` (typically ~0.05 mm scaled into the host drawing's units).
/// Non-cut entities and open cut loops are ignored cleanly.
pub fn cut_hatches(entities: &[EntityType], tolerance: f64) -> Vec<EntityType> {
    let tol = tolerance.abs().max(1e-9);
    let mut buckets: BTreeMap<u32, ElementBucket> = BTreeMap::new();

    for entity in entities {
        let EntityType::Line(line) = entity else {
            continue;
        };
        if line.common.layer != CUT_LAYER {
            continue;
        }
        let a = [line.start.x, line.start.y];
        let b = [line.end.x, line.end.y];
        if !a[0].is_finite()
            || !a[1].is_finite()
            || !b[0].is_finite()
            || !b[1].is_finite()
            || dist(a, b) <= tol
        {
            continue;
        }
        let Some(src) = source::read(&line.common) else {
            continue;
        };
        let header_values = extract_header_values(&line.common);
        for elem in src.elements {
            let bucket = buckets.entry(elem.step_id).or_insert_with(|| ElementBucket {
                ifc_type: elem.ifc_type.to_owned(),
                global_id: elem.global_id.to_owned(),
                header_values: header_values.clone(),
                segments: Vec::new(),
                elevation: line.start.z,
            });
            bucket.segments.push((a, b));
        }
    }

    let mut hatches = Vec::new();
    for (step_id, bucket) in buckets {
        let loops = extract_closed_loops(&bucket.segments, tol);
        if loops.is_empty() {
            continue;
        }
        if let Some(hatch) = build_hatch(step_id, &bucket, &loops) {
            hatches.push(hatch);
        }
    }
    hatches
}

fn extract_header_values(common: &document::entities::EntityCommon) -> Vec<String> {
    let Some(record) = common.extended_data.get_record(source::APPLICATION) else {
        return Vec::new();
    };
    record
        .values
        .iter()
        .filter_map(|v| match v {
            XDataValue::String(s) if !s.starts_with("ifc=") => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn build_hatch(step_id: u32, bucket: &ElementBucket, loops: &[Vec<[f64; 2]>]) -> Option<EntityType> {
    // Compute signed area (abs) for each loop and classify outer vs hole via containment depth.
    let areas: Vec<f64> = loops.iter().map(|l| signed_area(l).abs()).collect();
    let mut hatch = Hatch::solid();
    hatch.is_associative = false;
    hatch.elevation = bucket.elevation;
    hatch.common.layer = CUT_HATCH_LAYER.into();

    for (i, poly) in loops.iter().enumerate() {
        let mut depth = 0usize;
        let test_pt = poly[0];
        for (j, other) in loops.iter().enumerate() {
            if i != j && areas[j] > areas[i] && point_in_polygon(test_pt, other) {
                depth += 1;
            }
        }
        let mut boundary = if depth % 2 == 0 {
            BoundaryPath::external()
        } else {
            BoundaryPath::new()
        };
        boundary.flags.set_polyline(true);
        let mut edge = PolylineEdge::new(Vec::new(), true);
        for p in poly {
            edge.add_vertex(Vector2::new(p[0], p[1]), 0.0);
        }
        boundary.edges.push(BoundaryEdge::Polyline(edge));
        hatch.add_path(boundary);
    }

    if hatch.paths.is_empty() {
        return None;
    }

    let mut data = ExtendedDataRecord::new(source::APPLICATION);
    for value in &bucket.header_values {
        data.add_value(XDataValue::String(value.clone()));
    }
    data.add_value(XDataValue::String(format!(
        "ifc={step_id}|{}|{}",
        bucket.ifc_type, bucket.global_id
    )));
    hatch.common.extended_data.add_record(data);

    Some(EntityType::Hatch(Box::new(hatch)))
}

fn extract_closed_loops(segments: &[([f64; 2], [f64; 2])], tol: f64) -> Vec<Vec<[f64; 2]>> {
    if segments.len() < 3 {
        return Vec::new();
    }

    // 1. Weld endpoints within `tol` using a spatial hash grid.
    let mut vertices: Vec<[f64; 2]> = Vec::new();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut weld = |p: [f64; 2]| -> usize {
        let cx = (p[0] / tol).floor() as i64;
        let cy = (p[1] / tol).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid.get(&(cx + dx, cy + dy)) {
                    for &idx in bucket {
                        if dist(vertices[idx], p) <= tol {
                            return idx;
                        }
                    }
                }
            }
        }
        let idx = vertices.len();
        vertices.push(p);
        grid.entry((cx, cy)).or_default().push(idx);
        idx
    };

    // 2. Build deduplicated undirected adjacency list.
    let mut edge_set: HashSet<(usize, usize)> = HashSet::new();
    for &(a, b) in segments {
        let u = weld(a);
        let v = weld(b);
        if u != v {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_set.insert(key);
        }
    }
    if edge_set.len() < 3 {
        return Vec::new();
    }

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];
    for &(u, v) in &edge_set {
        adj[u].push(v);
        adj[v].push(u);
    }

    // 3. Iteratively prune degree-1 (dangling) vertices.
    let mut queue: Vec<usize> = (0..adj.len()).filter(|&i| adj[i].len() == 1).collect();
    while let Some(u) = queue.pop() {
        if adj[u].len() != 1 {
            continue;
        }
        let v = adj[u].pop().unwrap();
        if let Some(pos) = adj[v].iter().position(|&w| w == u) {
            adj[v].swap_remove(pos);
            if adj[v].len() == 1 {
                queue.push(v);
            }
        }
    }

    // 4. Find connected components among remaining vertices (all have degree >= 2).
    let mut visited_v = vec![false; vertices.len()];
    let mut result = Vec::new();
    let min_area = tol * tol * 4.0;

    for start in 0..vertices.len() {
        if visited_v[start] || adj[start].len() < 2 {
            continue;
        }
        let mut comp = Vec::new();
        let mut stack = vec![start];
        visited_v[start] = true;
        while let Some(u) = stack.pop() {
            comp.push(u);
            for &v in &adj[u] {
                if !visited_v[v] {
                    visited_v[v] = true;
                    stack.push(v);
                }
            }
        }

        let is_simple_cycle = comp.iter().all(|&v| adj[v].len() == 2);
        if is_simple_cycle {
            if let Some(poly) = walk_simple_cycle(start, &adj, &vertices, tol, min_area) {
                result.push(poly);
            }
        } else {
            // Component with branch vertices (e.g. touching corners or shared internal edges):
            // trace minimal CCW interior faces via directed half-edge sharpest-left-turn walk.
            extract_planar_faces(&comp, &adj, &vertices, tol, min_area, &mut result);
        }
    }

    result
}

fn walk_simple_cycle(
    start: usize,
    adj: &[Vec<usize>],
    vertices: &[[f64; 2]],
    tol: f64,
    min_area: f64,
) -> Option<Vec<[f64; 2]>> {
    let mut ring = vec![vertices[start]];
    let mut prev = start;
    let mut curr = adj[start][0];
    let limit = vertices.len() + 1;
    while curr != start {
        if ring.len() > limit {
            return None;
        }
        ring.push(vertices[curr]);
        let next = if adj[curr][0] == prev {
            adj[curr][1]
        } else {
            adj[curr][0]
        };
        prev = curr;
        curr = next;
    }
    simplify_and_validate(ring, tol, min_area)
}

fn extract_planar_faces(
    comp: &[usize],
    adj: &[Vec<usize>],
    vertices: &[[f64; 2]],
    tol: f64,
    min_area: f64,
    out: &mut Vec<Vec<[f64; 2]>>,
) {
    // Collect all directed half-edges in this component.
    let mut half_edges: Vec<(usize, usize)> = Vec::new();
    for &u in comp {
        for &v in &adj[u] {
            half_edges.push((u, v));
        }
    }
    let mut used: HashSet<(usize, usize)> = HashSet::new();
    let max_steps = half_edges.len() + 1;

    for &(u0, v0) in &half_edges {
        if used.contains(&(u0, v0)) {
            continue;
        }
        let mut face_verts = Vec::new();
        let mut curr_u = u0;
        let mut curr_v = v0;
        let mut closed = false;

        for _ in 0..max_steps {
            if !used.insert((curr_u, curr_v)) {
                break;
            }
            face_verts.push(curr_u);
            if curr_v == u0 {
                closed = true;
                break;
            }
            // Pick outgoing edge from curr_v with the largest CCW angle from (curr_v -> curr_u),
            // i.e. the sharpest left turn, which traces bounded faces CCW (positive signed area).
            let Some(next) = sharpest_left_turn(curr_u, curr_v, &adj[curr_v], vertices) else {
                break;
            };
            curr_u = curr_v;
            curr_v = next;
        }

        if !closed || face_verts.len() < 3 {
            continue;
        }
        // Reject faces that revisit a vertex (non-simple pinch/bridge) or the unbounded CW face.
        let unique: HashSet<usize> = face_verts.iter().copied().collect();
        if unique.len() != face_verts.len() {
            continue;
        }
        let pts: Vec<[f64; 2]> = face_verts.into_iter().map(|i| vertices[i]).collect();
        if signed_area(&pts) <= min_area {
            continue;
        }
        if let Some(poly) = simplify_and_validate(pts, tol, min_area) {
            out.push(poly);
        }
    }
}

fn sharpest_left_turn(
    prev: usize,
    curr: usize,
    neighbors: &[usize],
    vertices: &[[f64; 2]],
) -> Option<usize> {
    let pc = vertices[curr];
    let pp = vertices[prev];
    let back_angle = (pp[1] - pc[1]).atan2(pp[0] - pc[0]);
    let mut best: Option<(f64, usize)> = None;
    for &n in neighbors {
        if n == prev {
            continue;
        }
        let pn = vertices[n];
        let out_angle = (pn[1] - pc[1]).atan2(pn[0] - pc[0]);
        let ccw = (out_angle - back_angle).rem_euclid(std::f64::consts::TAU);
        if best.is_none_or(|(best_ccw, _)| ccw > best_ccw) {
            best = Some((ccw, n));
        }
    }
    best.map(|(_, n)| n)
}

/// Drop redundant collinear intermediate vertices and ensure non-degenerate area.
fn simplify_and_validate(mut pts: Vec<[f64; 2]>, tol: f64, min_area: f64) -> Option<Vec<[f64; 2]>> {
    loop {
        if pts.len() < 3 {
            return None;
        }
        let n = pts.len();
        let mut next = Vec::with_capacity(n);
        for i in 0..n {
            let a = pts[(i + n - 1) % n];
            let b = pts[i];
            let c = pts[(i + 1) % n];
            if !is_collinear_on_segment(a, b, c, tol) {
                next.push(b);
            }
        }
        if next.len() == pts.len() {
            break;
        }
        pts = next;
    }
    if pts.len() < 3 || signed_area(&pts).abs() <= min_area {
        return None;
    }
    Some(pts)
}

fn is_collinear_on_segment(a: [f64; 2], b: [f64; 2], c: [f64; 2], tol: f64) -> bool {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let bcx = c[0] - b[0];
    let bcy = c[1] - b[1];
    let acx = c[0] - a[0];
    let acy = c[1] - a[1];
    let ac_len = acx.hypot(acy);
    if ac_len <= tol {
        return true;
    }
    let cross = (abx * acy - aby * acx).abs();
    let perp = cross / ac_len;
    let dot = abx * bcx + aby * bcy;
    perp <= tol && dot >= 0.0
}

fn signed_area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

fn point_in_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];
        let crosses = (pi[1] > p[1]) != (pj[1] > p[1]);
        if crosses {
            let x_int = (pj[0] - pi[0]) * (p[1] - pi[1]) / (pj[1] - pi[1]) + pi[0];
            if p[0] < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    fn cut_line(a: [f64; 2], b: [f64; 2], step_id: u32, ifc_type: &str) -> EntityType {
        let mut line = Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
        line.common.layer = CUT_LAYER.into();
        let mut data = ExtendedDataRecord::new(source::APPLICATION);
        data.add_value(XDataValue::String("v1".into()));
        data.add_value(XDataValue::String("file=test.ifc".into()));
        data.add_value(XDataValue::String(format!("ifc={step_id}|{ifc_type}|GID{step_id}")));
        line.common.extended_data.add_record(data);
        EntityType::Line(line)
    }

    #[test]
    fn closed_rectangle_produces_solid_hatch_with_provenance() {
        let lines = vec![
            cut_line([0.0, 0.0], [1000.0, 0.0], 40, "IFCWALL"),
            cut_line([1000.0, 0.0], [1000.0, 200.0], 40, "IFCWALL"),
            cut_line([1000.0, 200.0], [0.0, 200.0], 40, "IFCWALL"),
            cut_line([0.0, 200.0], [0.0, 0.0], 40, "IFCWALL"),
        ];
        let hatches = cut_hatches(&lines, 0.05);
        assert_eq!(hatches.len(), 1);
        let EntityType::Hatch(h) = &hatches[0] else {
            panic!("expected Hatch");
        };
        assert!(h.is_solid);
        assert_eq!(h.common.layer, CUT_HATCH_LAYER);
        assert_eq!(h.paths.len(), 1);
        assert!(h.paths[0].flags.is_external());
        let src = source::read(&h.common).expect("hatch should retain IFC provenance");
        assert_eq!(src.elements.len(), 1);
        assert_eq!(src.elements[0].step_id, 40);
        assert_eq!(src.elements[0].ifc_type, "IFCWALL");
    }

    #[test]
    fn open_u_shape_is_skipped_cleanly() {
        let lines = vec![
            cut_line([0.0, 0.0], [1000.0, 0.0], 40, "IFCWALL"),
            cut_line([1000.0, 0.0], [1000.0, 200.0], 40, "IFCWALL"),
            cut_line([1000.0, 200.0], [0.0, 200.0], 40, "IFCWALL"),
        ];
        assert!(cut_hatches(&lines, 0.05).is_empty());
    }

    #[test]
    fn hollow_column_produces_external_and_island_paths() {
        let mut lines = vec![
            // Outer 400x400
            cut_line([0.0, 0.0], [400.0, 0.0], 50, "IFCCOLUMN"),
            cut_line([400.0, 0.0], [400.0, 400.0], 50, "IFCCOLUMN"),
            cut_line([400.0, 400.0], [0.0, 400.0], 50, "IFCCOLUMN"),
            cut_line([0.0, 400.0], [0.0, 0.0], 50, "IFCCOLUMN"),
            // Inner 200x200 hole
            cut_line([100.0, 100.0], [300.0, 100.0], 50, "IFCCOLUMN"),
            cut_line([300.0, 100.0], [300.0, 300.0], 50, "IFCCOLUMN"),
            cut_line([300.0, 300.0], [100.0, 300.0], 50, "IFCCOLUMN"),
            cut_line([100.0, 300.0], [100.0, 100.0], 50, "IFCCOLUMN"),
        ];
        // Add a non-cut projection line that must be ignored
        let mut proj = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(500.0, 500.0, 0.0));
        proj.common.layer = crate::PROJECTION_LAYER.into();
        lines.push(EntityType::Line(proj));

        let hatches = cut_hatches(&lines, 0.05);
        assert_eq!(hatches.len(), 1);
        let EntityType::Hatch(h) = &hatches[0] else {
            panic!("expected Hatch");
        };
        assert_eq!(h.paths.len(), 2);
        assert_eq!(h.paths.iter().filter(|p| p.flags.is_external()).count(), 1);
        assert_eq!(h.paths.iter().filter(|p| !p.flags.is_external()).count(), 1);
    }

    #[test]
    fn touching_squares_same_element_split_into_two_faces() {
        // Two 100x100 squares of the same element sharing the edge x=100
        let lines = vec![
            cut_line([0.0, 0.0], [100.0, 0.0], 60, "IFCWALL"),
            cut_line([100.0, 0.0], [200.0, 0.0], 60, "IFCWALL"),
            cut_line([200.0, 0.0], [200.0, 100.0], 60, "IFCWALL"),
            cut_line([200.0, 100.0], [100.0, 100.0], 60, "IFCWALL"),
            cut_line([100.0, 100.0], [0.0, 100.0], 60, "IFCWALL"),
            cut_line([0.0, 100.0], [0.0, 0.0], 60, "IFCWALL"),
            cut_line([100.0, 0.0], [100.0, 100.0], 60, "IFCWALL"),
        ];
        let hatches = cut_hatches(&lines, 0.05);
        assert_eq!(hatches.len(), 1);
        let EntityType::Hatch(h) = &hatches[0] else {
            panic!("expected Hatch");
        };
        assert_eq!(h.paths.len(), 2);
    }

    #[test]
    fn real_two_walls_fixture_produces_two_cut_hatches() {
        let model = crate::load_model(crate::TWO_WALLS_FIXTURE).unwrap();
        let plan = crate::cad_plan(&model, "two-walls.ifc", 1.0, 1.5).unwrap();
        let hatches = cut_hatches(&plan.entities, 0.05);
        assert_eq!(hatches.len(), 2);
    }
}
