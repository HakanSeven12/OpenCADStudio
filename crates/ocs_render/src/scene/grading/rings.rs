//! The points along the rings of a graded face.

use super::*;

/// [`ring_points_by`] at the default angle.
pub(super) fn ring_points(ring: &[([f64; 3], f64)], spacing: f64, frame: Option<&Frame>) -> Vec<Vector3> {
    ring_points_by(ring, &[ring], spacing, TESSELLATION.1, frame)
}

/// A face's ring as a grading's record keeps it (each point with the bulge
/// of the segment that leaves it) as the points the group's surface takes:
/// each straight side in even pieces, as many as `spacing` goes into it
/// whole (measured: 25 in two, 20 in two, 50 in five), each arc by rays
/// at even angles from the corner it goes round (the point of the
/// grading's `rings` nearest its center, within half its radius), as
/// many pieces as the group's `angle` goes into the corner's turn, rounded
/// up, less one (measured with the
/// angle at 3 and 6 degrees on turns of 30, 45, 60, 90, 100 and 125: 10,
/// 14, 20, 29, 33, 41 and 5, 7, 10, 14, 16, 20; the spacing changes none),
/// the elevation running evenly along both; with its grading's `frame`, a
/// daylight side takes the points across from the footprint's instead (see
/// [`Frame::daylight_points`]).
// ponytail: a side of 1.5 spacings gives one piece; the application's
// rounding past halves is not measured, nor is why a turn the angle goes
// into whole gives a piece more at 30 and 60 degrees and not at 90.
pub(super) fn ring_points_by(ring: &[([f64; 3], f64)], rings: &[&[([f64; 3], f64)]], spacing: f64, angle: f64, frame: Option<&Frame>) -> Vec<Vector3> {
    let projected = frame.map(|f| f.daylight_points(ring, spacing)).unwrap_or_default();
    let mut points = Vec::with_capacity(ring.len());
    for (i, &(a, bulge)) in ring.iter().enumerate() {
        points.push(Vector3::new(a[0], a[1], a[2]));
        let Some(&(b, _)) = ring.get(i + 1) else { break };
        if let Some(Some(inside)) = projected.get(i) {
            points.extend(inside.iter().map(|&t| Vector3::new(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)));
            continue;
        }
        let arc = ocs_geom::geom2d::BulgeArc::from_bulge([a[0], a[1]], [b[0], b[1]], bulge);
        // A node of the footprint (any point of the rings without a frame):
        // the frame keeps its arcs as chords, so a point on one is no node.
        let node = |p: [f64; 3]| frame.is_none_or(|f| f.footprint.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= 1e-6 * (1.0 + p[0].abs().max(p[1].abs()))));
        let own = frame.is_some() && node(a) && node(b);
        // The corner an arc goes round and its turn there, signed as the arc.
        // Not its center: where the slope changes round the corner the
        // daylight's circle is off the node (measured: 0.21 off at radius
        // 2.02, the 95.74 degree arc), so the nearest node within half the
        // radius; another node is nearer only past an edge shorter than
        // twice that offset.
        let corner = arc.as_ref().map(|arc| {
            // A footprint's own arc goes round none.
            let (c, near) = (arc.center, |p: &[f64; 2]| (p[0] - arc.center[0]).hypot(p[1] - arc.center[1]));
            let v = rings
                .iter()
                .flat_map(|r| r.iter())
                .filter(|(p, _)| !own && node(*p))
                .map(|(p, _)| [p[0], p[1]])
                .filter(|p| *p != [a[0], a[1]] && *p != [b[0], b[1]] && near(p) < arc.radius / 2.0)
                .min_by(|p, q| near(p).total_cmp(&near(q)));
            let o = v.unwrap_or(c);
            let start = (a[1] - o[1]).atan2(a[0] - o[0]);
            let turn = ((b[1] - o[1]).atan2(b[0] - o[0]) - start).rem_euclid(std::f64::consts::TAU);
            (o, start, if arc.sweep < 0.0 { turn - std::f64::consts::TAU } else { turn }, v.is_some())
        });
        let step = if angle > 0.0 { angle } else { TESSELLATION.1 };
        let steps = match (&arc, corner) {
            // An arc no corner holds: a footprint's own arc in as many
            // pieces as the spacing goes into it, rounded up; the daylight
            // across from one in its pieces, each cut again the same way
            // (measured on a half circle of radius 15 at a spacing of 10
            // and 4: itself 5 and 12, its daylight at radius 25 10 and 24,
            // at radius 5 5 and 12, whatever the angle).
            (Some(arc), Some((.., false))) if spacing > 0.0 => {
                let pieces = |length: f64| (length / spacing).ceil().clamp(1.0, MAX_PIECES);
                let across = (frame.is_some() && !own)
                    .then(|| rings.iter().flat_map(|r| r.windows(2)).filter(|w| w[0].1 != 0.0 && node(w[0].0) && node(w[1].0)))
                    .into_iter()
                    .flatten()
                    .filter_map(|w| ocs_geom::geom2d::BulgeArc::from_bulge([w[0].0[0], w[0].0[1]], [w[1].0[0], w[1].0[1]], w[0].1))
                    .find(|o| (o.center[0] - arc.center[0]).hypot(o.center[1] - arc.center[1]) <= 1e-6 * (1.0 + arc.radius));
                let length = arc.radius * arc.sweep.abs();
                match across {
                    Some(o) => {
                        let n = pieces(o.radius * o.sweep.abs());
                        (n * pieces(length / n)).min(MAX_PIECES)
                    }
                    None => pieces(length),
                }
            }
            (_, Some((.., turn, _))) => ((turn.abs() / step).ceil() - 1.0).clamp(1.0, MAX_PIECES),
            // An end projection stays whole (measured: of 907 end
            // projections 20 or longer in 453 drawings none holds a point
            // of the surface; a face 150 long between its grading's ends,
            // k13, its footprint and far side cut at the spacing).
            (_, None) if spacing > 0.0 && !frame.is_some_and(|f| f.is_end(a, b)) => ((b[0] - a[0]).hypot(b[1] - a[1]) / spacing).floor().min(MAX_PIECES).ceil(),
            _ => 1.0,
        } as usize;
        points.extend((1..steps).map(|k| {
            let t = k as f64 / steps as f64;
            let z = a[2] + (b[2] - a[2]) * t;
            match (&arc, corner) {
                (Some(arc), Some((v, start, turn, _))) => {
                    // The ray from the corner meets the arc's circle.
                    let (sin, cos) = (start + turn * t).sin_cos();
                    let f = [v[0] - arc.center[0], v[1] - arc.center[1]];
                    let along = f[0] * cos + f[1] * sin;
                    let r = -along + (along * along - (f[0] * f[0] + f[1] * f[1] - arc.radius * arc.radius)).max(0.0).sqrt();
                    Vector3::new(v[0] + r * cos, v[1] + r * sin, z)
                }
                _ => Vector3::new(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z),
            }
        }));
    }
    points
}

/// The most pieces a straight side of a face is cut in, whatever spacing
/// the drawing's record gives.
pub(super) const MAX_PIECES: f64 = 10_000.0;

/// What a face's ring needs from its grading's site to place its daylight
/// points: the footprint line, the other gradings' projection segments
/// lying on it and its own end projections' segments.
pub(super) struct Frame {
    pub(super) footprint: Vec<[f64; 2]>,
    doubled: Vec<([f64; 2], [f64; 2])>,
    ends: Vec<([f64; 2], [f64; 2])>,
}

impl Frame {
    /// The frame of `grading` as its site's container keeps it.
    pub(super) fn of(document: &Document, grading: Handle) -> Option<Frame> {
        let (container, gradings) = document.objects.iter().filter(|(_, o)| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURE_STYLE")).find_map(|(h, _)| {
            let gradings = c3d::site_gradings(document, *h);
            gradings.iter().any(|g| g.grading == grading).then_some((*h, gradings))
        })?;
        let Some(document::objects::ObjectType::Civil(o)) = document.objects.get(&container) else { return None };
        let topology = o.topology()?;
        let points = |id: i32| -> Vec<[f64; 2]> {
            topology.edge_ids.iter().position(|e| *e == id && id != 0).map(|i| topology.edges[i].iter().map(|v| [v.point.x, v.point.y]).collect()).unwrap_or_default()
        };
        let own = gradings.iter().find(|g| g.grading == grading)?;
        let doubled = gradings
            .iter()
            .filter(|g| g.grading != grading)
            .flat_map(|g| [points(g.start_edge), points(g.end_edge)])
            .flat_map(|line| line.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>())
            .collect();
        let ends = [points(own.start_edge), points(own.end_edge)].iter().flat_map(|line| line.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()).collect();
        Some(Frame { footprint: points(own.footprint_edge), doubled, ends })
    }

    /// Whether `a`..`b` is a segment of the grading's own end projections.
    fn is_end(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let same = |p: [f64; 2], q: [f64; 3]| (p[0] - q[0]).hypot(p[1] - q[1]) <= 1e-9 * (1.0 + q[0].abs().max(q[1].abs()));
        self.ends.iter().any(|(p, q)| (same(*p, a) && same(*q, b)) || (same(*q, a) && same(*p, b)))
    }

    fn on_footprint(&self, p: [f64; 2]) -> bool {
        let f = self.foot(p);
        (f[0] - p[0]).hypot(f[1] - p[1]) <= 1e-6 * (1.0 + p[0].abs().max(p[1].abs()))
    }

    /// The footprint's point nearest `p` (`p` itself without a footprint).
    pub(super) fn foot(&self, p: [f64; 2]) -> [f64; 2] {
        self.footprint
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length = dx * dx + dy * dy;
                let t = if length > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
                [a[0] + dx * t, a[1] + dy * t]
            })
            .min_by(|f, g| (f[0] - p[0]).hypot(f[1] - p[1]).total_cmp(&(g[0] - p[0]).hypot(g[1] - p[1])))
            .unwrap_or(p)
    }

    /// For each straight daylight side of `ring` (neither end on the
    /// footprint), the parameters along it of the points the surface puts
    /// there: where the lines square to the footprint from the footprint's
    /// points meet it (measured: a pad's daylight side takes a point across
    /// from every point its footprint side keeps, the side's own pieces and
    /// its straight-through nodes, t1; of another grading's projection lying
    /// on the footprint only its later node in the ring, s1 and u1). `None`
    /// for every other side.
    fn daylight_points(&self, ring: &[([f64; 3], f64)], spacing: f64) -> Vec<Option<Vec<f64>>> {
        let xy = |i: usize| [ring[i].0[0], ring[i].0[1]];
        let on: Vec<bool> = (0..ring.len()).map(|i| self.on_footprint(xy(i))).collect();
        let sides = ring.len().saturating_sub(1);
        let footprint_side = |i: usize| on[i] && on[i + 1] && ring[i].1 == 0.0 && self.on_footprint([(xy(i)[0] + xy(i + 1)[0]) / 2.0, (xy(i)[1] + xy(i + 1)[1]) / 2.0]);
        let same = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) <= 1e-9 * (1.0 + p[0].abs().max(p[1].abs()));
        let doubled = |i: usize| self.doubled.iter().any(|(p, q)| (same(*p, xy(i)) && same(*q, xy(i + 1))) || (same(*q, xy(i)) && same(*p, xy(i + 1))));
        let unit = |i: usize| {
            let (a, b) = (xy(i), xy(i + 1));
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        // The footprint's points, each with its side's direction.
        let mut stations: Vec<([f64; 2], [f64; 2])> = Vec::new();
        for i in (0..sides).filter(|i| footprint_side(*i)) {
            let (a, b, d) = (xy(i), xy(i + 1), unit(i));
            let pieces = if spacing > 0.0 { ((b[0] - a[0]).hypot(b[1] - a[1]) / spacing).floor().min(MAX_PIECES) as usize } else { 1 };
            stations.extend((1..pieces).map(|k| {
                let t = k as f64 / pieces as f64;
                ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], d)
            }));
            // The node it runs on to, when the footprint goes straight
            // through it.
            let next = if i + 1 == sides { 0 } else { i + 1 };
            if footprint_side(next) && (d[0] * unit(next)[1] - d[1] * unit(next)[0]).abs() < 1e-9 && !doubled(next) {
                stations.push((b, d));
            }
        }
        // A ring the footprint does not bound (a closed grading's daylight
        // ring, its footprint ring apart) keeps its sides cut evenly
        // (measured: the same points, s1).
        // ponytail: the points across from the other ring's footprint are
        // not measured apart from the even cut.
        if !(0..sides).any(footprint_side) {
            return Vec::new();
        }
        let daylight: Vec<usize> = (0..sides).filter(|i| !on[*i] && !on[i + 1] && ring[*i].1 == 0.0).collect();
        let mut out: Vec<Option<Vec<f64>>> = (0..sides).map(|i| daylight.contains(&i).then(Vec::new)).collect();
        for (p, d) in stations {
            let n = [-d[1], d[0]];
            // The nearest daylight side the square line meets.
            let hit = daylight
                .iter()
                .filter_map(|&i| {
                    let (a, b) = (xy(i), xy(i + 1));
                    let e = [b[0] - a[0], b[1] - a[1]];
                    let det = e[0] * n[1] - e[1] * n[0];
                    if det.abs() < 1e-12 {
                        return None;
                    }
                    let w = [p[0] - a[0], p[1] - a[1]];
                    let t = (w[0] * n[1] - w[1] * n[0]) / det;
                    let u = (w[0] * e[1] - w[1] * e[0]) / det;
                    (t > 1e-9 && t < 1.0 - 1e-9).then_some((i, t, u.abs()))
                })
                .min_by(|x, y| x.2.total_cmp(&y.2));
            if let Some((i, t, _)) = hit {
                if let Some(Some(list)) = out.get_mut(i) {
                    list.push(t);
                }
            }
        }
        for list in out.iter_mut().flatten() {
            list.sort_by(f64::total_cmp);
            list.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        }
        out
    }
}
