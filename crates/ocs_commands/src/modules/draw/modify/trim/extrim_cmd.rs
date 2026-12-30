use super::*;
use crate::command::result::DocumentEdit;

// ══════════════════════════════════════════════════════════════════════════
// ExtrimCommand — EXTRIM (Express-Tools cookie-cutter trim). #253
//
// Pick one boundary, then a side: every object crossing the boundary is trimmed
// on the picked side. Objects the boundary does not cut stay as they are; the
// Erase option erases those lying wholly on that side too (#6254). The side
// test is a parity count — a segment from a candidate point to the pick point
// that crosses the boundary an even number of times lands on the pick side.
// ══════════════════════════════════════════════════════════════════════════

/// Extend `Geo::Line` boundary edges so a line boundary cuts across the whole
/// drawing (EXTRIM treats a line boundary as infinite).

pub fn extend_line_geos(geos: &mut [Geo]) {
    for g in geos.iter_mut() {
        if let Geo::Line { handle, p1, p2 } = g {
            let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
            if dx.hypot(dy) > 1e-9 {
                // Same as `imply_edge_geos`: the boundary reaches as far as its
                // line does, so say so rather than picking a length.
                *g = Geo::InfLine {
                    handle: *handle,
                    bx: p1[0],
                    by: p1[1],
                    dx,
                    dy,
                };
            }
        }
    }
}

/// What stays of a curve cut at `ts`: the spans whose middle is not `gone`,
/// neighbours joined. `ends` is the curve's own parameter range; a `closed`
/// one has no ends, so its last span runs on past the seam.
///
/// `None` when all of it stays, an empty list when all of it is gone.
pub fn kept_spans(
    ts: &[f64],
    ends: (f64, f64),
    closed: bool,
    gone: &dyn Fn(f64) -> bool,
) -> Option<Vec<(f64, f64)>> {
    const EPS: f64 = 1e-6;
    let (from, to) = ends;
    let mut cuts: Vec<f64> = if closed {
        ts.iter().map(|t| from + (t - from).rem_euclid(to - from)).collect()
    } else {
        ts.iter().copied().filter(|t| *t > from + EPS && *t < to - EPS).collect()
    };
    cuts.sort_by(f64::total_cmp);
    if closed {
        let first = cuts.first().copied().unwrap_or(from);
        cuts.insert(0, first);
        cuts.push(first + (to - from));
    } else {
        cuts.insert(0, from);
        cuts.push(to);
    }
    cuts.dedup_by(|b, a| *b - *a < EPS);
    let middle = |a: f64, b: f64| match (a.is_finite(), b.is_finite()) {
        (true, true) => (a + b) * 0.5,
        (true, false) => a + 1.0,
        (false, true) => b - 1.0,
        (false, false) => 0.0,
    };
    let mut pieces: Vec<(f64, f64, bool)> = cuts
        .windows(2)
        .map(|w| (w[0], w[1], gone(middle(w[0], w[1]))))
        .collect();
    if pieces.iter().all(|piece| !piece.2) {
        return None;
    }
    if closed {
        // Start behind a removed piece, so that no kept run is split.
        let start = pieces.iter().position(|piece| piece.2).map_or(0, |i| i + 1) % pieces.len();
        pieces.rotate_left(start);
        let wrapped = pieces.len() - start;
        for piece in &mut pieces[wrapped..] {
            piece.0 += to - from;
            piece.1 += to - from;
        }
    }
    let mut kept: Vec<(f64, f64)> = Vec::new();
    let mut open = false;
    for (a, b, gone) in pieces {
        match kept.last_mut() {
            Some(last) if open && !gone => last.1 = b,
            _ if !gone => kept.push((a, b)),
            _ => {}
        }
        open = !gone;
    }
    for span in &mut kept {
        if closed && span.0 >= to {
            span.0 -= to - from;
            span.1 -= to - from;
        }
    }
    Some(kept)
}

/// What stays of `e` when the side of the boundary `side` names is cut away:
/// `None` when it does not reach that side, an empty list when it lies wholly
/// on it. The pieces keep the type and the properties of the object.
pub fn extrim_entity(
    e: &EntityType,
    geos: &[Geo],
    side: &dyn Fn([f64; 2]) -> bool,
) -> Option<Vec<EntityType>> {
    let h = e.common().handle;
    let on = |curve: &Curve, t: f64| side(curve.point_at(t));
    match e {
        EntityType::Line(l) => {
            let (p1, p2) = ([l.start.x, l.start.y], [l.end.x, l.end.y]);
            let ts = line_seg_ts(p1[0], p1[1], p2[0], p2[1], h, geos);
            let kept = kept_spans(&ts, (0.0, 1.0), false, &|t| side(lerp2(p1, p2, t)))?;
            Some(kept.into_iter().filter_map(|span| line_span(l, span)).collect())
        }
        EntityType::Arc(a) => {
            let (from, to) = (a.start_angle, a.end_angle);
            let ts = arc_seg_ts(a.center.x, a.center.y, a.radius, from, to, h, geos);
            let sweep = match norm(to) - norm(from) {
                s if s <= 0.0 => s + TAU,
                s => s,
            };
            let kept = kept_spans(&ts, (0.0, 1.0), false, &|t| {
                let angle = from + sweep * t;
                side([
                    a.center.x + a.radius * angle.cos(),
                    a.center.y + a.radius * angle.sin(),
                ])
            })?;
            Some(kept.into_iter().filter_map(|span| arc_span(a, span)).collect())
        }
        EntityType::Circle(c) => {
            let ts = arc_seg_ts(c.center.x, c.center.y, c.radius, 0.0, TAU, h, geos);
            let kept = kept_spans(&ts, (0.0, 1.0), true, &|t| {
                let (sin, cos) = (t * TAU).sin_cos();
                side([c.center.x + c.radius * cos, c.center.y + c.radius * sin])
            })?;
            Some(kept.into_iter().map(|span| circle_span(c, span)).collect())
        }
        EntityType::Ellipse(el) => {
            let a = el.major_axis.x.hypot(el.major_axis.y);
            let b = a * el.minor_axis_ratio;
            if a < 1e-9 || b < 1e-9 {
                return None;
            }
            let (nx, ny) = (el.major_axis.x / a, el.major_axis.y / a);
            let t0 = el.start_parameter;
            let mut t1 = el.end_parameter;
            if t1 <= t0 {
                t1 += TAU;
            }
            let (cx, cy) = (el.center.x, el.center.y);
            let ts = ellipse_seg_ts(cx, cy, a, b, nx, ny, t0, t1, h, geos);
            let closed = (t1 - t0 - TAU).abs() < 1e-9;
            let kept = kept_spans(&ts, (0.0, 1.0), closed, &|t| {
                let (sin, cos) = (t0 + (t1 - t0) * t).sin_cos();
                let (u, v) = (a * cos, b * sin);
                side([cx + u * nx - v * ny, cy + u * ny + v * nx])
            })?;
            Some(kept.into_iter().filter_map(|span| ellipse_span(el, span)).collect())
        }
        EntityType::Spline(s) => {
            let curve = Curve::Nurbs(spline_to_nurbs(s)?);
            let ts = cut_params(&curve, h, geos);
            let kept = kept_spans(&ts, (0.0, 1.0), is_closed_spline(s), &|t| on(&curve, t.rem_euclid(1.0)))?;
            Some(kept.into_iter().filter_map(|span| spline_span(s, span)).collect())
        }
        EntityType::Ray(r) => {
            let curve = ray_curve(r);
            let ts = cut_params(&curve, h, geos);
            let kept = kept_spans(&ts, (0.0, f64::INFINITY), false, &|t| on(&curve, t))?;
            Some(kept.into_iter().filter_map(|span| ray_span(r, span)).collect())
        }
        EntityType::XLine(x) => {
            let curve = xline_curve(x);
            let ts = cut_params(&curve, h, geos);
            let ends = (f64::NEG_INFINITY, f64::INFINITY);
            let kept = kept_spans(&ts, ends, false, &|t| on(&curve, t))?;
            Some(kept.into_iter().filter_map(|span| xline_span(x, span)).collect())
        }
        EntityType::LwPolyline(p) => Some(
            lwpoly_spans_kept(p, geos, side)?
                .into_iter()
                .filter_map(|(a, b)| extract_sub_polyline(p, a, b))
                .map(EntityType::LwPolyline)
                .collect(),
        ),
        EntityType::Polyline3D(p) => {
            let Some(plan) = plan_of_polyline3d(p) else {
                return extrim_sampled(e, geos, side);
            };
            Some(
                lwpoly_spans_kept(&plan, geos, side)?
                    .into_iter()
                    .filter_map(|span| polyline3d_span(p, span))
                    .map(|piece| EntityType::Polyline3D(Box::new(piece)))
                    .collect(),
            )
        }
        EntityType::Polyline(_) | EntityType::Polyline2D(_) => {
            extrim_sampled(e, geos, side)
        }
        _ => None,
    }
}

/// The stretches of a polyline [`extrim_entity`] keeps.
fn lwpoly_spans_kept(
    p: &LwPolyline,
    geos: &[Geo],
    side: &dyn Fn([f64; 2]) -> bool,
) -> Option<Vec<(f64, f64)>> {
    let n = p.vertices.len();
    if n < 2 {
        return None;
    }
    let total = if p.is_closed { n } else { n - 1 };
    let ts = lwpoly_cut_params(p, geos);
    kept_spans(&ts, (0.0, total as f64), p.is_closed, &|t| {
        let segment = t.floor();
        let i = segment as usize % total;
        let (a, b) = (&p.vertices[i], &p.vertices[(i + 1) % n]);
        let (a, b, bulge) = (
            [a.location.x, a.location.y],
            [b.location.x, b.location.y],
            a.bulge,
        );
        side(match BulgeArc::from_bulge(a, b, bulge) {
            Some(arc) => arc.sample(t - segment),
            None => lerp2(a, b, t - segment),
        })
    })
}

/// Sample any entity to a dense XY polyline for the sampled trim path.
/// Plan-view sampling of any entity, at the density the editing previews
/// have always used.
///
/// One tessellation rather than a case per type. The per-type version this
/// replaced had drifted from the drawing's own: it sampled an arc at 16
/// segments per radian against the renderer's 20, sampled a spline at a
/// fixed 96 points however long it was, and read an arc's centre as world
/// coordinates when the entity stores it in its OCS.
///
/// Unbounded curves come back empty — a ray has no finite point list, and
/// how far to run it is the caller's decision. [`fence_sample_xy`] makes it.

pub fn sample_entity_xy(e: &EntityType) -> Vec<[f64; 2]> {
    // A polyline is sampled through its exploded segments so that a caller
    // walking the result sees the same seams the rest of TRIM does.
    if matches!(
        e,
        EntityType::LwPolyline(_)
            | EntityType::Polyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Polyline3D(_)
    ) {
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for seg in crate::modules::draw::modify::explode::explode_polyline_segments(e) {
            let sp = sample_entity_xy(&seg);
            // A segment with no plan-view shape samples to nothing — an
            // edge-on plane has no XY curve, so `entity_curve_xy` declines it.
            // Skipping it here also keeps the seam test below from comparing
            // two `None`s and then slicing an empty sample (#1318).
            if sp.is_empty() {
                continue;
            }
            if pts.last() == sp.first() {
                pts.extend_from_slice(&sp[1..]);
            } else {
                pts.extend(sp);
            }
        }
        if pts.is_empty() {
            return projected_polyline_points_xy(e);
        }
        return pts;
    }
    let Some(curve) = entity_curve_xy(e) else {
        return vec![];
    };
    if curve.extent() != KernelExtent::Bounded {
        return vec![];
    }
    curve.tessellate(SAMPLE_SEGMENTS_PER_RADIAN)
}

/// Dense XY sampling of any entity for the removal preview (lines are
/// subdivided and circles closed so the preview cut follows the boundary).

pub fn preview_sample_xy(e: &EntityType) -> Vec<[f64; 2]> {
    match e {
        EntityType::Line(l) => {
            let p1 = [l.start.x, l.start.y];
            let p2 = [l.end.x, l.end.y];
            (0..=24).map(|i| lerp2(p1, p2, i as f64 / 24.0)).collect()
        }
        EntityType::Circle(c) => {
            let steps = 64usize;
            (0..=steps)
                .map(|i| {
                    let a = TAU * (i as f64 / steps as f64);
                    [
                        c.center.x + c.radius * a.cos(),
                        c.center.y + c.radius * a.sin(),
                    ]
                })
                .collect()
        }
        // Polylines sample only their vertices — subdivide the straight
        // segments so the preview cut follows the boundary instead of
        // jumping at the nearest vertex (#340).
        EntityType::LwPolyline(_)
        | EntityType::Polyline(_)
        | EntityType::Polyline2D(_)
        | EntityType::Polyline3D(_) => {
            let mut pts: Vec<[f64; 2]> = Vec::new();
            for seg in crate::modules::draw::modify::explode::explode_polyline_segments(e) {
                let sp: Vec<[f64; 2]> = match &seg {
                    EntityType::Line(l) => {
                        let p1 = [l.start.x, l.start.y];
                        let p2 = [l.end.x, l.end.y];
                        (0..=24).map(|i| lerp2(p1, p2, i as f64 / 24.0)).collect()
                    }
                    _ => sample_entity_xy(&seg),
                };
                if sp.is_empty() {
                    continue;
                }
                if pts.last() == sp.first() {
                    pts.extend_from_slice(&sp[1..]);
                } else {
                    pts.extend(sp);
                }
            }
            if pts.is_empty() {
                return projected_polyline_points_xy(e);
            }
            pts
        }
        _ => sample_entity_xy(e),
    }
}

/// Project a planar polyline into the XY working plane and sample its curve.
/// This covers imported OCS polylines whose extrusion normal prevents the
/// older entity-explosion path from producing world-XY line/arc pieces.

pub fn projected_polyline_points_xy(e: &EntityType) -> Vec<[f64; 2]> {
    entity_curve_xy(e)
        .filter(|curve| curve.extent() == KernelExtent::Bounded)
        .map(|curve| curve.tessellate(SAMPLE_SEGMENTS_PER_RADIAN))
        .unwrap_or_default()
}

/// Append the sub-runs of `pts` for which `take` holds to `out` as one wire's
/// point list, separated from earlier content by a NaN pen-up.

pub fn collect_runs(
    pts: &[[f64; 2]],
    take: &dyn Fn([f64; 2]) -> bool,
    out: &mut Vec<[f32; 3]>,
) {
    let mut run: Vec<[f64; 2]> = Vec::new();
    let flush = |run: &mut Vec<[f64; 2]>, out: &mut Vec<[f32; 3]>| {
        if run.len() >= 2 {
            if !out.is_empty() {
                out.push([f32::NAN, f32::NAN, f32::NAN]);
            }
            out.extend(run.iter().map(|p| [p[0] as f32, p[1] as f32, 0.0]));
        }
        run.clear();
    };
    for &p in pts {
        if take(p) {
            run.push(p);
        } else {
            flush(&mut run, out);
        }
    }
    flush(&mut run, out);
}

/// Build a preview wire from a NaN-break point list.

pub fn preview_wire(points: Vec<[f32; 3]>, color: [f32; 4], name: &str) -> WireModel {
    WireModel {
        bg_adapt: None,
        point_marker: None,
        world_width: 0.0,
        display_visible: true,
        snap_only: false,
        plot_visible: true,
        fill_is_3d: false,
        fill_is_2d_solid: false,
        render_instance: None,
        dash_from_start: false,
        name: name.into(),
        color,
        selected: false,
        line_weight_px: 1.0,
        aci: 0,
        aabb: WireModel::UNBOUNDED_AABB,
        plinegen: true,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: points.into(),
            points_low: Default::default(),
            key_vertices: vec![],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Insert the exact boundary crossings between consecutive samples so a
/// sampled cut lands ON the boundary instead of at the nearest sample. A
/// polyline samples only its vertices, so without this a straight segment
/// crossing the boundary was cut at the wrong place — or not at all when
/// both endpoints were on the kept side (#340).

pub fn insert_boundary_crossings(pts: &[[f64; 2]], geos: &[Geo]) -> Vec<[f64; 2]> {
    let Some(last) = pts.last() else {
        return Vec::new();
    };
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(pts.len());
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        out.push(a);
        let mut ts = line_seg_ts(a[0], a[1], b[0], b[1], Handle::NULL, geos);
        ts.sort_by(|x, y| x.total_cmp(y));
        for t in ts {
            if t > 1e-6 && t < 1.0 - 1e-6 {
                out.push(lerp2(a, b, t));
            }
        }
    }
    out.push(*last);
    out
}

/// [`extrim_entity`] for the polylines no cut is solved on: the surviving pieces are
/// LwPolylines with the properties of the original.
/// Classification is per SEGMENT midpoint (samples + exact crossings), so a
/// vertex sitting exactly on the boundary can't flip the parity test.

pub fn extrim_sampled(
    e: &EntityType,
    geos: &[Geo],
    side: &dyn Fn([f64; 2]) -> bool,
) -> Option<Vec<EntityType>> {
    let pts = sample_entity_xy(e);
    if pts.len() < 2 {
        return None;
    }
    let dense = insert_boundary_crossings(&pts, geos);
    let seg_kept: Vec<bool> = dense
        .windows(2)
        .map(|w| !side([(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5]))
        .collect();
    if seg_kept.iter().all(|&k| k) {
        return None; // wholly on the kept side — untouched
    }
    if seg_kept.iter().all(|&k| !k) {
        return Some(vec![]); // wholly on the pick side
    }
    let mut runs: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    for (i, &kept) in seg_kept.iter().enumerate() {
        if kept {
            if cur.is_empty() {
                cur.push(dense[i]);
            }
            cur.push(dense[i + 1]);
        } else if cur.len() >= 2 {
            runs.push(std::mem::take(&mut cur));
        } else {
            cur.clear();
        }
    }
    if cur.len() >= 2 {
        runs.push(cur);
    }
    Some(
        runs.into_iter()
            .map(|run| {
                let mut pl = LwPolyline::new();
                pl.common = e.common().clone();
                pl.common.handle = Handle::NULL;
                pl.is_closed = false;
                pl.vertices = run
                    .into_iter()
                    .map(|p| LwVertex::from_coords(p[0], p[1]))
                    .collect();
                EntityType::LwPolyline(pl)
            })
            .collect(),
    )
}

pub struct ExtrimCommand {
    pub all: Vec<(Handle, EntityType)>,
    pub boundary: Option<Handle>,
    pub geos: Vec<Geo>,
    /// Objects wholly on the picked side go too, not only the parts cut off.
    pub erase_uncut: bool,
}

impl ExtrimCommand {
    pub fn new(all: Vec<(Handle, EntityType)>) -> Self {
        let all = all
            .into_iter()
            .map(|(handle, entity)| (handle, trim_target(entity)))
            .collect();
        Self {
            all,
            boundary: None,
            geos: Vec::new(),
            erase_uncut: false,
        }
    }
}

impl CadCommand for ExtrimCommand {
    fn name(&self) -> &'static str {
        "EXTRIM"
    }

    fn prompt(&self) -> String {
        if self.boundary.is_none() {
            crate::t!("EXTRIM  Select cutting boundary:").into_owned()
        } else {
            crate::t!("EXTRIM  Click the side to trim away:").into_owned()
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.boundary.is_none() {
            return Vec::new();
        }
        let label = if self.erase_uncut {
            "Erase uncut objects: Yes"
        } else {
            "Erase uncut objects: No"
        };
        vec![crate::command::CmdOption::new(label, "E")]
    }

    fn wants_text_input(&self) -> bool {
        self.boundary.is_some()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match text.trim().to_uppercase().as_str() {
            "E" | "ERASE" if self.boundary.is_some() => {
                self.erase_uncut = !self.erase_uncut;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.boundary.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        let Some((_, e)) = self.all.iter().find(|(h, _)| *h == handle) else {
            return CmdResult::ReportError(
                crate::t!("That object cannot be a cutting edge.").into_owned(),
            );
        };
        let mut geos = build_geos(std::slice::from_ref(e));
        // Only a picked LINE boundary is treated as infinite. A polyline
        // explodes into per-segment Line geos — extending those turns a
        // closed boundary into a grid of infinite lines and the parity
        // side-test breaks (#340).
        if matches!(e, EntityType::Line(_)) {
            extend_line_geos(&mut geos);
        }
        if geos.is_empty() {
            return CmdResult::ReportError(
                crate::t!("That object cannot be a cutting edge.").into_owned(),
            );
        }
        self.boundary = Some(handle);
        self.geos = geos;
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let Some(bh) = self.boundary else {
            return CmdResult::NeedPoint;
        };
        let q = [pt.x, pt.y];
        let geos = self.geos.clone();
        let side = |m: [f64; 2]| {
            line_seg_ts(m[0], m[1], q[0], q[1], Handle::NULL, &geos)
                .len()
                .is_multiple_of(2)
        };
        let repl: Vec<(Handle, Vec<EntityType>)> = self
            .all
            .iter()
            .filter(|(h, _)| *h != bh)
            .filter_map(|(h, e)| Some((*h, extrim_entity(e, &geos, &side)?)))
            .filter(|(_, pieces)| self.erase_uncut || !pieces.is_empty())
            .collect();
        if repl.is_empty() {
            return CmdResult::ReportError(
                crate::t!("Nothing crosses the object there.").into_owned(),
            );
        }
        CmdResult::Edit(DocumentEdit::ReplaceMany(repl, Vec::new()))
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let Some(bh) = self.boundary else {
            return Vec::new();
        };
        if self.geos.is_empty() {
            return Vec::new();
        }
        let q = [pt.x, pt.y];
        let geos = &self.geos;
        let side = |m: [f64; 2]| {
            line_seg_ts(m[0], m[1], q[0], q[1], Handle::NULL, geos)
                .len()
                .is_multiple_of(2)
        };
        // What the pick side loses; the surviving side keeps its look.
        let mut removed: Vec<[f32; 3]> = Vec::new();
        for (h, e) in &self.all {
            if *h == bh {
                continue;
            }
            let pts = preview_sample_xy(e);
            if pts.len() < 2 {
                continue;
            }
            if !self.erase_uncut && pts.iter().all(|&p| side(p)) {
                continue;
            }
            collect_runs(&pts, &side, &mut removed);
        }
        let mut boundary_pts: Vec<[f32; 3]> = Vec::new();
        if let Some((_, be)) = self.all.iter().find(|(h, _)| *h == bh) {
            boundary_pts = preview_sample_xy(be)
                .into_iter()
                .map(|p| [p[0] as f32, p[1] as f32, 0.0])
                .collect();
        }

        // The boundary in the selection halo, the side the pick removes in
        // the removal halo; the kept side keeps its look.
        let mut out = Vec::new();
        if boundary_pts.len() >= 2 {
            out.push(preview_wire(boundary_pts, WireModel::SELECTED, "extrim_boundary").into_halo(WireModel::SELECTED));
        }
        if removed.len() >= 2 {
            let color = WireModel::remove();
            out.push(preview_wire(removed, color, "extrim_remove").into_halo(color));
        }
        out
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["EXTRIM"] }); // ExtrimCommand
