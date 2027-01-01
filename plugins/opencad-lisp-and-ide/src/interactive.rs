use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use ocs_plugin_api::host::{CommandStep, Document as CadDocument, EntityType, Handle, InteractiveCommand, PreviewWire};

#[derive(Debug, Clone)]
pub enum InteractiveResponse {
    Point([f64; 3]),
    CursorMove([f64; 3]),
    Text(String),
    Enter,
    EntityPick { handle: u64, pt: [f64; 3] },
    Selection(Vec<u64>),
    Dialog(ocs_plugin_api::dialog::DialogResponse),
    DialogAction {
        event: ocs_plugin_api::dialog::DialogEvent,
        resp_tx: Sender<ocs_plugin_api::dialog::DialogActionResponse>,
    },
    Cancelled,
}

#[derive(Debug, Clone)]
pub enum PointOrTextResult {
    Point([f64; 3]),
    Text(String),
    Enter,
    Cancelled,
}

#[derive(Debug, Clone)]
pub enum EntityPickResult {
    Picked(u64, [f64; 3]),
    Text(String),
    Enter,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionMode {
    Point,
    /// Point picking that also forwards non-coordinate typed text and Enter
    /// (used for `getpoint`, `getcorner`, `getdist`, `getangle`, `getorient` with `initget`).
    /// `number`: a bare number is the answer, not a distance along the cursor.
    PointWithText { number: Option<ocs_plugin_api::host::NumberKind> },
    /// `grread`: a point, or Enter as a key.
    GrRead,
    EntityPick,
    /// `entsel` with `initget` keywords or arbitrary input enabled.
    EntityPickWithText,
    Selection,
    Text { free_text: bool },
    /// A number step: the host reads the typed text as a number of this
    /// kind (`getreal`, `getint`) and hands it on as plain text.
    Number(ocs_plugin_api::host::NumberKind),
    /// `getdist`: a point, or a typed number the host reads as a real
    /// (other typed text, such as coordinates, reaches the plugin as typed).
    PointOrNumber,
}

/// What a [`InteractionMode::PointOrNumber`] step got.
#[derive(Debug, Clone, PartialEq)]
pub enum PointOrText {
    Point([f64; 3]),
    /// Typed text; empty for Enter.
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerInteractiveState {
    WaitingForInput,
    Finished,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum RubberBandSpec {
    #[default]
    None,
    Line { from: [f64; 3], color: Option<[f32; 4]> },
    Rectangle { corner: [f64; 3], color: Option<[f32; 4]> },
    Circle { center: [f64; 3], color: Option<[f32; 4]> },
    Arc3Point { p1: [f64; 3], p2: [f64; 3], color: Option<[f32; 4]> },
    ArcCenterStart { center: [f64; 3], start: [f64; 3], color: Option<[f32; 4]> },
    TangentArc { start: [f64; 3], tangent: [f64; 3], color: Option<[f32; 4]> },
    Custom { wires: Vec<Vec<[f64; 3]>>, color: Option<[f32; 4]> },
}

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

pub fn dbg_trace(msg: &str) {
    if std::env::var_os("OCS_TRACE").is_some() {
        use std::io::Write;
        let path = crate::paths::plugin_data_file("interactive_trace.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[{:?}] {}", std::time::SystemTime::now(), msg);
        }
    }
}

fn circumcircle_3p(p1: [f64; 3], p2: [f64; 3], p3: [f64; 3]) -> Option<([f64; 3], f64, bool)> {
    let ax = p1[0];
    let ay = p1[1];
    let bx = p2[0];
    let by = p2[1];
    let cx = p3[0];
    let cy = p3[1];

    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-10 {
        return None;
    }

    let a_sq = ax * ax + ay * ay;
    let b_sq = bx * bx + by * by;
    let c_sq = cx * cx + cy * cy;

    let ux = (a_sq * (by - cy) + b_sq * (cy - ay) + c_sq * (ay - by)) / d;
    let uy = (a_sq * (cx - bx) + b_sq * (ax - cx) + c_sq * (bx - ax)) / d;
    let r = ((ax - ux).powi(2) + (ay - uy).powi(2)).sqrt();

    let cross = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    let ccw = cross > 0.0;

    Some(([ux, uy, p1[2]], r, ccw))
}

fn dist_to_segment(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-12 {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
}

/// Points along an arc from `start` over the signed angle `sweep`, both ends included.
fn arc_points(center: [f64; 3], radius: f64, start: f64, sweep: f64) -> Vec<[f64; 3]> {
    let steps = ((sweep.abs() / 10f64.to_radians()).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let a = start + sweep * i as f64 / steps as f64;
            [center[0] + radius * a.cos(), center[1] + radius * a.sin(), center[2]]
        })
        .collect()
}

/// Points of the polyline segment from `a` to `b` without `a`, following its bulge.
fn bulge_points(a: [f64; 3], b: [f64; 3], bulge: f64) -> Vec<[f64; 3]> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if bulge.abs() < 1e-9 || dx.hypot(dy) < 1e-12 {
        return vec![b];
    }
    let k = (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = [(a[0] + b[0]) / 2.0 - dy * k, (a[1] + b[1]) / 2.0 + dx * k, a[2]];
    let (rx, ry) = (a[0] - center[0], a[1] - center[1]);
    let mut pts = arc_points(center, rx.hypot(ry), ry.atan2(rx), 4.0 * bulge.atan());
    pts.remove(0);
    pts
}

/// Outline of an entity as preview wires (lines, circles, arcs, polylines; INSERTs through their
/// block's entities). Shapes without an outline here (text, hatches, ...) add nothing.
pub fn entity_preview_wires(
    ent: &EntityType,
    doc: Option<&CadDocument>,
    depth: u32,
    out: &mut Vec<PreviewWire>,
) {
    match ent {
        EntityType::Line(l) => out.push(PreviewWire::line(
            [l.start.x, l.start.y, l.start.z],
            [l.end.x, l.end.y, l.end.z],
            None,
        )),
        EntityType::Circle(c) => out.push(PreviewWire::circle([c.center.x, c.center.y, c.center.z], c.radius, None)),
        EntityType::Arc(a) => out.push(PreviewWire::arc(
            [a.center.x, a.center.y, a.center.z],
            a.radius,
            a.start_angle,
            a.end_angle,
            None,
        )),
        EntityType::LwPolyline(p) => {
            let at = |i: usize| {
                let v = &p.vertices[i % p.vertices.len()];
                [v.location.x, v.location.y, p.elevation]
            };
            let n = p.vertices.len();
            let segments = if p.is_closed { n } else { n.saturating_sub(1) };
            let mut pts: Vec<[f64; 3]> = Vec::new();
            for i in 0..segments {
                if i == 0 {
                    pts.push(at(0));
                }
                pts.extend(bulge_points(at(i), at(i + 1), p.vertices[i].bulge));
            }
            if pts.len() >= 2 {
                out.push(PreviewWire::new(pts));
            }
        }
        EntityType::Text(_) | EntityType::MText(_) => {
            if depth == 0 {
                out.push(PreviewWire::entity(ent.clone()));
            } else if let Some([bl, br, tr, tl]) = crate::rust_lisp::extents::text_box_corners(ent) {
                out.push(PreviewWire::new(vec![bl, br, tr, tl, bl]));
            }
        }
        EntityType::Insert(ins) => {
            let Some(doc) = doc else { return };
            if depth >= 3 {
                return;
            }
            let Some(rec) = doc.block_records.get(&ins.block_name) else { return };
            let mut inner = Vec::new();
            for h in &rec.entity_handles {
                if let Some(e) = doc.get_entity(*h) {
                    entity_preview_wires(e, Some(doc), depth + 1, &mut inner);
                }
            }
            let base = &rec.base_point;
            let (sx, sy, sz) = (ins.x_scale(), ins.y_scale(), ins.z_scale());
            let (sin, cos) = ins.rotation.sin_cos();
            let (ox, oy, oz) = (ins.insert_point.x, ins.insert_point.y, ins.insert_point.z);
            let xf = |p: [f64; 3]| -> [f64; 3] {
                let (x, y) = ((p[0] - base.x) * sx, (p[1] - base.y) * sy);
                [ox + x * cos - y * sin, oy + x * sin + y * cos, oz + (p[2] - base.z) * sz]
            };
            // Curves go through as points, so a mirrored or stretched insert keeps its shape.
            for w in inner {
                let (points, color) = match w {
                    PreviewWire::Polyline { points, color } => (points, color),
                    PreviewWire::Circle { center, radius, color } => {
                        (arc_points(center, radius, 0.0, std::f64::consts::TAU), color)
                    }
                    PreviewWire::Arc { center, radius, start_angle_rad, end_angle_rad, color } => {
                        let turn = (end_angle_rad - start_angle_rad).rem_euclid(std::f64::consts::TAU);
                        let sweep = if turn < 1e-12 { std::f64::consts::TAU } else { turn };
                        (arc_points(center, radius, start_angle_rad, sweep), color)
                    }
                    PreviewWire::Entity(_) => continue,
                };
                out.push(PreviewWire::Polyline { points: points.into_iter().map(xf).collect(), color });
            }
        }
        _ => {}
    }
}

/// Convert a WCS point into the OCS defined by extrusion vector `normal` (arbitrary axis algorithm).
fn wcs_to_ocs_pt(pt: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let nlen = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if nlen < 1e-12 {
        return pt;
    }
    let az = [normal[0] / nlen, normal[1] / nlen, normal[2] / nlen];
    if (az[0].abs() < 1e-12) && (az[1].abs() < 1e-12) && (az[2] - 1.0).abs() < 1e-12 {
        return pt;
    }
    let ref_v = if az[0].abs() < (1.0 / 64.0) && az[1].abs() < (1.0 / 64.0) {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let ax_raw = [
        ref_v[1] * az[2] - ref_v[2] * az[1],
        ref_v[2] * az[0] - ref_v[0] * az[2],
        ref_v[0] * az[1] - ref_v[1] * az[0],
    ];
    let ax_len = (ax_raw[0] * ax_raw[0] + ax_raw[1] * ax_raw[1] + ax_raw[2] * ax_raw[2]).sqrt();
    let ax = [ax_raw[0] / ax_len, ax_raw[1] / ax_len, ax_raw[2] / ax_len];
    let ay = [
        az[1] * ax[2] - az[2] * ax[1],
        az[2] * ax[0] - az[0] * ax[2],
        az[0] * ax[1] - az[1] * ax[0],
    ];
    [
        pt[0] * ax[0] + pt[1] * ax[1] + pt[2] * ax[2],
        pt[0] * ay[0] + pt[1] * ay[1] + pt[2] * ay[2],
        pt[0] * az[0] + pt[1] * az[1] + pt[2] * az[2],
    ]
}

/// Exact 2D distance from `(px, py)` to a bulged polyline segment from `a` to `b`.
fn dist_to_bulge_segment(px: f64, py: f64, a: [f64; 2], b: [f64; 2], bulge: f64) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let chord = dx.hypot(dy);
    if bulge.abs() < 1e-9 || chord < 1e-12 {
        return dist_to_segment(px, py, a[0], a[1], b[0], b[1]);
    }
    let k = (1.0 - bulge * bulge) / (4.0 * bulge);
    let cx = (a[0] + b[0]) * 0.5 - dy * k;
    let cy = (a[1] + b[1]) * 0.5 + dx * k;
    let r = (a[0] - cx).hypot(a[1] - cy);
    let start = (a[1] - cy).atan2(a[0] - cx);
    let sweep = 4.0 * bulge.atan();
    let ang = (py - cy).atan2(px - cx);
    let tau = std::f64::consts::TAU;
    let on_arc = if sweep >= 0.0 {
        (ang - start).rem_euclid(tau) <= sweep + 1e-12
    } else {
        (start - ang).rem_euclid(tau) <= (-sweep) + 1e-12
    };
    if on_arc {
        ((px - cx).hypot(py - cy) - r).abs()
    } else {
        (px - a[0]).hypot(py - a[1]).min((px - b[0]).hypot(py - b[1]))
    }
}

fn is_z_axis_normal(normal: [f64; 3]) -> bool {
    let nlen = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    nlen < 1e-12 || (normal[0].abs() < 1e-12 * nlen && normal[1].abs() < 1e-12 * nlen)
}

fn min_dist_to_bulge_polyline<F>(px: f64, py: f64, n: usize, closed: bool, at: F) -> f64
where
    F: Fn(usize) -> ([f64; 2], f64),
{
    if n == 0 {
        return f64::MAX;
    }
    if n == 1 {
        let (p0, _) = at(0);
        return (px - p0[0]).hypot(py - p0[1]);
    }
    let segments = if closed { n } else { n - 1 };
    let mut best = f64::MAX;
    for i in 0..segments {
        let (a2, bulge) = at(i);
        let (b2, _) = at((i + 1) % n);
        best = best.min(dist_to_bulge_segment(px, py, a2, b2, bulge));
    }
    best
}

pub(crate) fn distance_to_entity(entity: &EntityType, pt: [f64; 3]) -> f64 {
    let px = pt[0];
    let py = pt[1];
    match entity {
        EntityType::Line(l) => dist_to_segment(px, py, l.start.x, l.start.y, l.end.x, l.end.y),
        EntityType::Arc(a) => {
            let dx = px - a.center.x;
            let dy = py - a.center.y;
            let d_center = (dx * dx + dy * dy).sqrt();
            let d_radius = (d_center - a.radius).abs();
            let angle = dy.atan2(dx).rem_euclid(2.0 * std::f64::consts::PI);
            let s = a.start_angle.rem_euclid(2.0 * std::f64::consts::PI);
            let e = a.end_angle.rem_euclid(2.0 * std::f64::consts::PI);
            let on_arc = if s <= e {
                angle >= s && angle <= e
            } else {
                angle >= s || angle <= e
            };
            if on_arc {
                d_radius
            } else {
                let p1x = a.center.x + a.radius * a.start_angle.cos();
                let p1y = a.center.y + a.radius * a.start_angle.sin();
                let p2x = a.center.x + a.radius * a.end_angle.cos();
                let p2y = a.center.y + a.radius * a.end_angle.sin();
                let d1 = ((px - p1x).powi(2) + (py - p1y).powi(2)).sqrt();
                let d2 = ((px - p2x).powi(2) + (py - p2y).powi(2)).sqrt();
                d1.min(d2)
            }
        }
        EntityType::Circle(c) => {
            let dx = px - c.center.x;
            let dy = py - c.center.y;
            ((dx * dx + dy * dy).sqrt() - c.radius).abs()
        }
        EntityType::Point(p) => {
            let dx = px - p.location.x;
            let dy = py - p.location.y;
            (dx * dx + dy * dy).sqrt()
        }
        EntityType::LwPolyline(p) => {
            let norm = [p.normal.x, p.normal.y, p.normal.z];
            let ocs = wcs_to_ocs_pt(pt, norm);
            let d2d = min_dist_to_bulge_polyline(ocs[0], ocs[1], p.vertices.len(), p.is_closed, |i| {
                let v = &p.vertices[i];
                ([v.location.x, v.location.y], v.bulge)
            });
            if d2d == f64::MAX || is_z_axis_normal(norm) {
                d2d
            } else {
                d2d.hypot(ocs[2] - p.elevation)
            }
        }
        EntityType::Polyline2D(p) => {
            let norm = [p.normal.x, p.normal.y, p.normal.z];
            let ocs = wcs_to_ocs_pt(pt, norm);
            let d2d = min_dist_to_bulge_polyline(ocs[0], ocs[1], p.vertices.len(), p.is_closed(), |i| {
                let v = &p.vertices[i];
                ([v.location.x, v.location.y], v.bulge)
            });
            if d2d == f64::MAX || is_z_axis_normal(norm) {
                d2d
            } else {
                d2d.hypot(ocs[2] - p.elevation)
            }
        }
        EntityType::Polyline3D(p) => {
            let n = p.vertices.len();
            if n == 0 {
                return f64::MAX;
            }
            if n == 1 {
                let v = p.vertices[0].position;
                return (px - v.x).hypot(py - v.y);
            }
            let segments = if p.is_closed() { n } else { n - 1 };
            let mut best = f64::MAX;
            for i in 0..segments {
                let a = p.vertices[i].position;
                let b = p.vertices[(i + 1) % n].position;
                best = best.min(dist_to_segment(px, py, a.x, a.y, b.x, b.y));
            }
            best
        }
        EntityType::Ellipse(e) => {
            let maj = [e.major_axis.x, e.major_axis.y, e.major_axis.z];
            let norm = [e.normal.x, e.normal.y, e.normal.z];
            let nlen = (norm[0] * norm[0] + norm[1] * norm[1] + norm[2] * norm[2]).sqrt();
            if nlen < 1e-12 {
                return f64::MAX;
            }
            let nz = [norm[0] / nlen, norm[1] / nlen, norm[2] / nlen];
            let min_axis = [
                (nz[1] * maj[2] - nz[2] * maj[1]) * e.minor_axis_ratio,
                (nz[2] * maj[0] - nz[0] * maj[2]) * e.minor_axis_ratio,
                (nz[0] * maj[1] - nz[1] * maj[0]) * e.minor_axis_ratio,
            ];
            let c = [e.center.x, e.center.y, e.center.z];
            let raw_sweep = (e.end_parameter - e.start_parameter).rem_euclid(std::f64::consts::TAU);
            let sweep = if raw_sweep < 1e-12 {
                std::f64::consts::TAU
            } else {
                raw_sweep
            };
            // The chords stay within 0.01 units of the curve, so a large ellipse is
            // not missed between them.
            let r = (maj[0] * maj[0] + maj[1] * maj[1] + maj[2] * maj[2]).sqrt();
            let steps = ((sweep * (r / 0.08).sqrt()).ceil() as usize).clamp(64, 8192);
            let eval_pt = |t: f64| {
                let (s, co) = t.sin_cos();
                [
                    c[0] + co * maj[0] + s * min_axis[0],
                    c[1] + co * maj[1] + s * min_axis[1],
                ]
            };
            let mut prev = eval_pt(e.start_parameter);
            let mut best = f64::MAX;
            for i in 1..=steps {
                let next = eval_pt(e.start_parameter + sweep * (i as f64 / steps as f64));
                best = best.min(dist_to_segment(px, py, prev[0], prev[1], next[0], next[1]));
                prev = next;
            }
            best
        }
        EntityType::Text(_) | EntityType::MText(_) => {
            if let Some([c0, c1, c2, c3]) = crate::rust_lisp::extents::text_box_corners(entity) {
                let quad = [[c0[0], c0[1]], [c1[0], c1[1]], [c2[0], c2[1]], [c3[0], c3[1]]];
                if point_in_quad_2d(px, py, quad) {
                    // Not 0: a line that runs through the text's box and is
                    // picked itself comes first. Within the pick distance.
                    let height = match entity {
                        EntityType::Text(t) => t.height,
                        EntityType::MText(t) => t.height,
                        _ => 0.0,
                    };
                    return (0.1 * height.abs()).min(1.0);
                }
                let mut best = f64::MAX;
                for i in 0..4 {
                    let a = quad[i];
                    let b = quad[(i + 1) % 4];
                    best = best.min(dist_to_segment(px, py, a[0], a[1], b[0], b[1]));
                }
                best
            } else {
                let p = match entity {
                    EntityType::Text(t) => t.insertion_point,
                    EntityType::MText(mt) => mt.insertion_point,
                    _ => unreachable!(),
                };
                (px - p.x).hypot(py - p.y)
            }
        }
        _ => f64::MAX,
    }
}

fn point_in_quad_2d(px: f64, py: f64, q: [[f64; 2]; 4]) -> bool {
    let mut has_pos = false;
    let mut has_neg = false;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0]);
        if cross > 1e-12 {
            has_pos = true;
        } else if cross < -1e-12 {
            has_neg = true;
        }
        if has_pos && has_neg {
            return false;
        }
    }
    has_pos || has_neg
}

pub struct InteractiveCoordinator {
    prompt: Mutex<String>,
    mode: Mutex<InteractionMode>,
    selection_buffer: Mutex<Vec<u64>>,
    tx: Mutex<Sender<InteractiveResponse>>,
    done: Mutex<bool>,
    pub error: Mutex<Option<String>>,
    status_tx: Mutex<Sender<WorkerInteractiveState>>,
    status_rx: Mutex<Receiver<WorkerInteractiveState>>,
    waiting_in_step: AtomicBool,
    ack_tx: Mutex<Sender<()>>,
    ack_rx: Mutex<Receiver<()>>,
    pub pending_entities: Mutex<Vec<EntityType>>,
    /// Handle -> index accelerator for `pending_entities` (always locked after `pending_entities`).
    pending_index: Mutex<std::collections::HashMap<Handle, usize>>,
    pub doc_snapshot: Arc<Mutex<Option<CadDocument>>>,
    pub rubber_band: Mutex<RubberBandSpec>,
    pub modal_dialog: Mutex<Option<ocs_plugin_api::dialog::DialogDef>>,
    pub pending_panel_updates: Mutex<Vec<(String, std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>)>>,
    pub queued_commands: Mutex<Vec<String>>,
    pub is_single_selection: AtomicBool,
    pub is_reject_locked: AtomicBool,
    pub is_point_only: AtomicBool,
    /// The user ended the command with Esc.
    cancelled: AtomicBool,
    /// Transient vectors the host shows (last committed frame).
    pub gr_vectors: Mutex<Vec<PreviewWire>>,
    /// Vectors the worker is building for the next frame (`redraw` clears, `grdraw`/`grvecs` add).
    /// They become visible together at the worker's next input wait, so the host never sees the
    /// half-built frame between `(redraw)` and `(grvecs ...)`.
    pub gr_staging: Mutex<Vec<PreviewWire>>,
    /// Outline wires of the entities the worker holds pending, as of the last committed frame.
    pub gr_entity_wires: Mutex<Vec<PreviewWire>>,
    /// Existing document entities modified in-place while `grread` is active, so their
    /// live preview outlines track the cursor until the command finishes.
    gr_modified_handles: Mutex<Vec<Handle>>,
    /// Counts committed frames; a cursor move waits for it to advance so the preview matches the cursor.
    pub gr_frame: AtomicU64,
    pub gr_track_cursor: AtomicBool,
    /// The worker's last answer was a cursor move, which the host awaits no step for.
    answered_move: AtomicBool,
    /// Temporary block names created only in `doc_snapshot` during unhosted cursor moves
    /// in this interactive session (cleared automatically when the session ends).
    snapshot_only_blocks: Mutex<std::collections::HashSet<String>>,
    /// How long one host event waits for the worker to reach its next input prompt (ms).
    step_timeout_ms: std::sync::atomic::AtomicU64,
}

/// Default wait for the worker's next prompt. Kept under the host's 30 s request timeout.
const DEFAULT_STEP_TIMEOUT_MS: u64 = 20_000;

impl InteractiveCoordinator {
    pub fn new(
        initial_prompt: String,
        mode: InteractionMode,
        tx: Sender<InteractiveResponse>,
        status_tx: Sender<WorkerInteractiveState>,
        status_rx: Receiver<WorkerInteractiveState>,
        doc_snapshot: Arc<Mutex<Option<CadDocument>>>,
    ) -> Self {
        let (ack_tx, ack_rx) = channel();
        Self {
            prompt: Mutex::new(initial_prompt),
            mode: Mutex::new(mode),
            selection_buffer: Mutex::new(Vec::new()),
            tx: Mutex::new(tx),
            done: Mutex::new(false),
            error: Mutex::new(None),
            status_tx: Mutex::new(status_tx),
            status_rx: Mutex::new(status_rx),
            waiting_in_step: AtomicBool::new(false),
            ack_tx: Mutex::new(ack_tx),
            ack_rx: Mutex::new(ack_rx),
            pending_entities: Mutex::new(Vec::new()),
            pending_index: Mutex::new(std::collections::HashMap::new()),
            doc_snapshot,
            rubber_band: Mutex::new(RubberBandSpec::None),
            modal_dialog: Mutex::new(None),
            pending_panel_updates: Mutex::new(Vec::new()),
            queued_commands: Mutex::new(Vec::new()),
            is_single_selection: AtomicBool::new(false),
            is_reject_locked: AtomicBool::new(false),
            is_point_only: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            gr_vectors: Mutex::new(Vec::new()),
            gr_staging: Mutex::new(Vec::new()),
            gr_entity_wires: Mutex::new(Vec::new()),
            gr_modified_handles: Mutex::new(Vec::new()),
            gr_frame: AtomicU64::new(0),
            gr_track_cursor: AtomicBool::new(false),
            answered_move: AtomicBool::new(false),
            snapshot_only_blocks: Mutex::new(std::collections::HashSet::new()),
            step_timeout_ms: std::sync::atomic::AtomicU64::new(DEFAULT_STEP_TIMEOUT_MS),
        }
    }

    pub fn set_step_timeout(&self, d: Duration) {
        self.step_timeout_ms.store(d.as_millis() as u64, Ordering::SeqCst);
    }

    pub fn is_answered_move(&self) -> bool {
        self.answered_move.load(Ordering::SeqCst)
    }

    pub fn is_snapshot_only_block(&self, name: &str) -> bool {
        self.snapshot_only_blocks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&name.to_ascii_uppercase())
    }

    pub fn mark_snapshot_only_block(&self, name: &str) {
        self.snapshot_only_blocks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_ascii_uppercase());
    }

    pub fn take_snapshot_only_block(&self, name: &str) -> bool {
        self.snapshot_only_blocks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&name.to_ascii_uppercase())
    }

    fn is_snapshot_only_insert(&self, ent: &EntityType) -> bool {
        matches!(ent, EntityType::Insert(ins) if self.is_snapshot_only_block(&ins.block_name))
    }

    /// Drain pending entities that can be committed to the host. Inserts of
    /// snapshot-only temporary blocks are never sent to the host: they are kept
    /// alive for preview while the session continues (`drop_snapshot_only == false`)
    /// and discarded when the session ends (`drop_snapshot_only == true`).
    fn drain_committable_entities(&self, drop_snapshot_only: bool) -> Vec<EntityType> {
        let mut entities = self.pending_entities.lock().unwrap_or_else(|e| e.into_inner());
        let mut keep = Vec::new();
        let mut commit = Vec::new();
        for ent in std::mem::take(&mut *entities) {
            if self.is_snapshot_only_insert(&ent) {
                if !drop_snapshot_only {
                    keep.push(ent);
                }
            } else {
                commit.push(ent);
            }
        }
        *entities = keep;
        if let Ok(mut idx) = self.pending_index.lock() {
            idx.clear();
            for (i, e) in entities.iter().enumerate() {
                idx.insert(e.common().handle, i);
            }
        }
        commit
    }

    pub fn push_gr_vector(&self, wire: PreviewWire) {
        if let Ok(mut vecs) = self.gr_staging.lock() {
            vecs.push(wire);
        }
    }

    pub fn clear_gr_vectors(&self) {
        if let Ok(mut vecs) = self.gr_staging.lock() {
            vecs.clear();
        }
    }

    pub fn is_gr_read_active(&self) -> bool {
        self.gr_track_cursor.load(Ordering::SeqCst)
            || self
                .mode
                .lock()
                .ok()
                .is_some_and(|m| *m == InteractionMode::GrRead)
    }

    pub fn mark_gr_modified(&self, handle: Handle) {
        if let Ok(mut list) = self.gr_modified_handles.lock() {
            if !list.contains(&handle) {
                list.push(handle);
            }
        }
    }

    pub fn unmark_gr_modified(&self, handle: Handle) {
        if let Ok(mut list) = self.gr_modified_handles.lock() {
            list.retain(|h| *h != handle);
        }
    }

    /// Publish the staged vectors and the pending entities' outlines as the frame the host draws.
    /// Called when the worker waits for input.
    pub fn commit_gr_frame(&self) {
        let staged = self.gr_staging.lock().map(|v| v.clone()).unwrap_or_default();
        if let Ok(mut vis) = self.gr_vectors.lock() {
            *vis = staged;
        }
        let ents: Vec<EntityType> = self
            .pending_entities
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        let mod_handles: Vec<Handle> = self
            .gr_modified_handles
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        let mut wires = Vec::new();
        if let Ok(guard) = self.doc_snapshot.lock() {
            for e in &ents {
                // Pending entities do not exist in the host document yet, so emit
                // them with Handle::NULL (nothing in the host document should be hidden).
                let mut preview_ent = e.clone();
                preview_ent.common_mut().handle = Handle::NULL;
                entity_preview_wires(&preview_ent, guard.as_ref(), 0, &mut wires);
            }
            if let Some(doc) = guard.as_ref() {
                for h in mod_handles {
                    // Existing document entities modified in-place keep their real
                    // handle so the host hides the stationary original during preview.
                    if let Some(e) = doc.get_entity(h) {
                        entity_preview_wires(e, Some(doc), 0, &mut wires);
                    }
                }
            }
        }
        if let Ok(mut w) = self.gr_entity_wires.lock() {
            *w = wires;
        }
        self.gr_frame.fetch_add(1, Ordering::SeqCst);
    }

    pub fn set_modal_dialog(&self, dialog: Option<ocs_plugin_api::dialog::DialogDef>) {
        if let Ok(mut d) = self.modal_dialog.lock() {
            *d = dialog;
        }
    }

    pub fn get_modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        self.modal_dialog.lock().ok().and_then(|d| d.clone())
    }

    pub fn has_modal_dialog(&self) -> bool {
        self.modal_dialog.lock().ok().is_some_and(|d| d.is_some())
    }

    fn send_response(&self, resp: InteractiveResponse) -> bool {
        self.tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(resp)
            .is_ok()
    }

    fn drain_stale_status(&self) -> Option<CommandStep> {
        let finished = {
            let rx = self.status_rx.lock().unwrap_or_else(|e| e.into_inner());
            let mut saw_finished = false;
            while let Ok(state) = rx.try_recv() {
                if matches!(state, WorkerInteractiveState::Finished) {
                    if let Ok(tx) = self.ack_tx.lock() {
                        let _ = tx.send(());
                    }
                    saw_finished = true;
                    break;
                }
            }
            saw_finished
        };
        if finished {
            Some(self.finished_step())
        } else {
            None
        }
    }

    pub fn handle_dialog_action(&self, event: ocs_plugin_api::dialog::DialogEvent) -> ocs_plugin_api::dialog::DialogActionResponse {
        if self.is_done() || self.get_error().is_some() {
            return ocs_plugin_api::dialog::DialogActionResponse::None;
        }
        let (resp_tx, resp_rx) = channel();
        if !self.send_response(InteractiveResponse::DialogAction { event, resp_tx }) {
            return ocs_plugin_api::dialog::DialogActionResponse::None;
        }
        resp_rx.recv().unwrap_or(ocs_plugin_api::dialog::DialogActionResponse::None)
    }

    pub fn handle_dialog_response(&self, response: ocs_plugin_api::dialog::DialogResponse) -> CommandStep {
        if self.is_done() || self.get_error().is_some() {
            return self.ended_step();
        }
        if let Ok(mut d) = self.modal_dialog.lock() {
            *d = None;
        }
        if let Some(step) = self.drain_stale_status() {
            return step;
        }
        let _ = self.send_response(InteractiveResponse::Dialog(response));
        self.wait_for_step()
    }

    pub fn set_rubber_band(&self, spec: RubberBandSpec) {
        if let Ok(mut rb) = self.rubber_band.lock() {
            *rb = spec;
        }
    }

    pub fn generate_preview_wires(&self, pt: [f64; 3]) -> Vec<PreviewWire> {
        let tracking = self.gr_track_cursor.swap(false, Ordering::SeqCst);
        if tracking {
            let frame0 = self.gr_frame.load(Ordering::SeqCst);
            if let Ok(tx) = self.tx.lock() {
                let _ = tx.send(InteractiveResponse::CursorMove(pt));
            }
            // Let the worker run its loop body for this move and reach its next grread, so the
            // vectors and entities drawn below belong to this cursor position.
            let deadline = std::time::Instant::now() + Duration::from_millis(60);
            while self.gr_frame.load(Ordering::SeqCst) == frame0
                && std::time::Instant::now() < deadline
                && !self.is_done()
            {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let spec = if let Ok(rb) = self.rubber_band.lock() {
            rb.clone()
        } else {
            return Vec::new();
        };

        let mut out = match spec {
            RubberBandSpec::None => Vec::new(),
            RubberBandSpec::Line { from, color } => {
                vec![PreviewWire::line(from, pt, color)]
            }
            RubberBandSpec::Rectangle { corner, color } => {
                let x1 = corner[0];
                let y1 = corner[1];
                let z = corner[2];
                let x2 = pt[0];
                let y2 = pt[1];
                vec![PreviewWire::Polyline {
                    points: vec![
                        [x1, y1, z],
                        [x2, y1, z],
                        [x2, y2, z],
                        [x1, y2, z],
                        [x1, y1, z],
                    ],
                    color,
                }]
            }
            RubberBandSpec::Circle { center, color } => {
                let dx = pt[0] - center[0];
                let dy = pt[1] - center[1];
                let r = (dx * dx + dy * dy).sqrt();
                if r < 1e-6 {
                    return Vec::new();
                }
                vec![PreviewWire::circle(center, r, color)]
            }
            RubberBandSpec::Arc3Point { p1, p2, color } => {
                if let Some((center, radius, ccw)) = circumcircle_3p(p1, p2, pt) {
                    let sa = (p1[1] - center[1]).atan2(p1[0] - center[0]);
                    let ea = (pt[1] - center[1]).atan2(pt[0] - center[0]);
                    let (start_angle_rad, end_angle_rad) = if ccw {
                        (sa, ea)
                    } else {
                        (ea, sa)
                    };
                    vec![PreviewWire::arc(center, radius, start_angle_rad, end_angle_rad, color)]
                } else {
                    vec![PreviewWire::Polyline {
                        points: vec![p1, p2, pt],
                        color,
                    }]
                }
            }
            RubberBandSpec::ArcCenterStart { center, start, color } => {
                let dx = start[0] - center[0];
                let dy = start[1] - center[1];
                let radius = (dx * dx + dy * dy).sqrt();
                if radius < 1e-6 {
                    return Vec::new();
                }
                let sa = dy.atan2(dx);
                let ea = (pt[1] - center[1]).atan2(pt[0] - center[0]);
                vec![PreviewWire::arc(center, radius, sa, ea, color)]
            }
            RubberBandSpec::TangentArc { start, tangent, color } => {
                let qx = pt[0] - start[0];
                let qy = pt[1] - start[1];
                let qlen = (qx * qx + qy * qy).sqrt();
                if qlen < 1e-6 {
                    return Vec::new();
                }
                let tlen = (tangent[0] * tangent[0] + tangent[1] * tangent[1]).sqrt();
                if tlen < 1e-9 {
                    return vec![PreviewWire::line(start, pt, color)];
                }
                let tx = tangent[0] / tlen;
                let ty = tangent[1] / tlen;
                let nx = -ty;
                let ny = tx;
                let dot = qx * nx + qy * ny;
                if dot.abs() < 1e-9 {
                    return vec![PreviewWire::line(start, pt, color)];
                }
                let h = (qlen * qlen) / (2.0 * dot);
                let cx = start[0] + h * nx;
                let cy = start[1] + h * ny;
                let radius = h.abs();
                let sa = (start[1] - cy).atan2(start[0] - cx);
                let ea = (pt[1] - cy).atan2(pt[0] - cx);
                let ccw = h > 0.0;
                let (start_angle_rad, end_angle_rad) = if ccw {
                    (sa, ea)
                } else {
                    (ea, sa)
                };
                vec![PreviewWire::arc([cx, cy, start[2]], radius, start_angle_rad, end_angle_rad, color)]
            }
            RubberBandSpec::Custom { wires, color } => {
                wires.into_iter().map(|points| PreviewWire::Polyline { points, color }).collect()
            }
        };
        if let Ok(vecs) = self.gr_vectors.lock() {
            out.extend(vecs.iter().cloned());
        }
        if tracking {
            if let Ok(w) = self.gr_entity_wires.lock() {
                out.extend(w.iter().cloned());
            }
        }
        out
    }

    pub fn set_prompt(&self, prompt: String) {
        if let Ok(mut p) = self.prompt.lock() {
            *p = prompt;
        }
    }

    pub fn set_mode(&self, mode: InteractionMode) {
        if let Ok(mut m) = self.mode.lock() {
            *m = mode;
        }
        if mode == InteractionMode::Selection {
            if let Ok(mut s) = self.selection_buffer.lock() {
                s.clear();
            }
        }
    }

    /// The entities not committed yet, when the command has to end with a dispatch: a step
    /// commits entities or dispatches, not both, so the dispatch adds them.
    pub fn take_entities_for_dispatch(&self, has_edits: bool) -> Vec<EntityType> {
        let has_commands = self.queued_commands.lock().is_ok_and(|cmds| !cmds.is_empty());
        if !has_edits && !has_commands {
            return Vec::new();
        }
        let taken = self
            .pending_entities
            .lock()
            .map(|mut list| {
                if let Ok(mut idx) = self.pending_index.lock() {
                    idx.clear();
                }
                std::mem::take(&mut *list)
            })
            .unwrap_or_default();
        taken
    }

    /// Resolves `handle` in `pending_entities` in O(1) amortized time using `pending_index`.
    fn lookup_pending_slot(
        list: &[EntityType],
        index: &mut std::collections::HashMap<Handle, usize>,
        handle: Handle,
    ) -> Option<usize> {
        if let Some(&pos) = index.get(&handle) {
            if list.get(pos).is_some_and(|e| e.common().handle == handle) {
                return Some(pos);
            }
        }
        if index.len() != list.len() {
            index.clear();
            for (i, e) in list.iter().enumerate() {
                index.insert(e.common().handle, i);
            }
            return index.get(&handle).copied();
        }
        None
    }

    pub fn find_pending_entity(&self, handle: Handle) -> Option<EntityType> {
        let list = self.pending_entities.lock().ok()?;
        let mut index = self.pending_index.lock().ok()?;
        let pos = Self::lookup_pending_slot(&list, &mut index, handle)?;
        list.get(pos).cloned()
    }

    pub fn update_pending_entity(&self, handle: Handle, ent: EntityType) -> bool {
        let Ok(mut list) = self.pending_entities.lock() else {
            return false;
        };
        let Ok(mut index) = self.pending_index.lock() else {
            return false;
        };
        if let Some(pos) = Self::lookup_pending_slot(&list, &mut index, handle) {
            list[pos] = ent;
            true
        } else {
            false
        }
    }

    pub fn remove_pending_entity(&self, handle: Handle) -> bool {
        let Ok(mut list) = self.pending_entities.lock() else {
            return false;
        };
        let Ok(mut index) = self.pending_index.lock() else {
            return false;
        };
        let Some(pos) = Self::lookup_pending_slot(&list, &mut index, handle) else {
            return false;
        };
        index.remove(&handle);
        if pos + 1 == list.len() {
            list.pop();
        } else {
            list.remove(pos);
            for (i, e) in list.iter().enumerate().skip(pos) {
                index.insert(e.common().handle, i);
            }
        }
        true
    }

    pub fn queue_command_first(&self, cmd: String) {
        if let Ok(mut cmds) = self.queued_commands.lock() {
            cmds.insert(0, cmd);
        }
    }

    pub fn queue_command(&self, cmd: String) {
        if let Ok(mut cmds) = self.queued_commands.lock() {
            cmds.push(cmd);
        }
    }

    pub fn set_single_selection(&self, single: bool) {
        self.is_single_selection.store(single, Ordering::SeqCst);
    }

    pub fn set_reject_locked(&self, reject: bool) {
        self.is_reject_locked.store(reject, Ordering::SeqCst);
    }

    pub fn set_point_only(&self, point_only: bool) {
        self.is_point_only.store(point_only, Ordering::SeqCst);
    }

    pub fn set_mode_flags(&self, reject_locked: bool, single_select: bool, point_only: bool) {
        self.set_reject_locked(reject_locked);
        self.set_single_selection(single_select);
        self.set_point_only(point_only);
    }

    pub fn mark_done(&self) {
        if let Ok(mut d) = self.done.lock() {
            *d = true;
        }
    }

    pub fn is_done(&self) -> bool {
        *self.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn prompt_str(&self) -> String {
        self.prompt.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn wants_object_pick(&self) -> bool {
        if let Ok(m) = self.mode.lock() {
            matches!(*m, InteractionMode::EntityPick | InteractionMode::EntityPickWithText)
        } else {
            false
        }
    }

    pub fn is_selection_gathering(&self) -> bool {
        if let Ok(m) = self.mode.lock() {
            *m == InteractionMode::Selection
        } else {
            false
        }
    }

    pub fn get_error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn notify_error(&self, err_msg: String) {
        if let Ok(mut e) = self.error.lock() {
            *e = Some(err_msg.clone());
        }
        // Broadcast error directly to OCIDE console
        crate::ide::server::broadcast_to_ide(&crate::ide::protocol::PluginToIde::ConsoleOutput {
            text: format!("\n[Error] {}\n", err_msg),
            is_error: true,
        });
        // Unblock wait_for_step first so host UI thread does not deadlock!
        self.notify_finished();
        // Push error directly to CAD command line asynchronously
        if let Some(s) = crate::context::get_global_sender() {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            crate::context::send_debug_host_async(
                s,
                PluginRequest::PushError(format!("\n[Error] {}\n", err_msg)),
            );
        }
    }

    pub fn notify_waiting_for_input(&self) {
        dbg_trace("notify_waiting_for_input: sending WaitingForInput");
        if let Ok(tx) = self.status_tx.lock() {
            let _ = tx.send(WorkerInteractiveState::WaitingForInput);
        }
    }

    pub fn notify_finished(&self) {
        self.mark_done();
        let was_waiting = self.waiting_in_step.load(Ordering::SeqCst);
        dbg_trace(&format!("notify_finished: start, was_waiting={}", was_waiting));
        if let Ok(tx) = self.status_tx.lock() {
            let _ = tx.send(WorkerInteractiveState::Finished);
        }
        dbg_trace("notify_finished: sent Finished");
        if was_waiting {
            if let Ok(rx) = self.ack_rx.lock() {
                dbg_trace("notify_finished: waiting ack_rx...");
                let ack_res = rx.recv_timeout(Duration::from_millis(500));
                dbg_trace(&format!("notify_finished: ack_rx returned {:?}", ack_res));
            }
        }
        dbg_trace("notify_finished: done");
    }

    pub fn wait_for_step(&self) -> CommandStep {
        self.waiting_in_step.store(true, Ordering::SeqCst);
        let rx = self.status_rx.lock().unwrap_or_else(|e| e.into_inner());
        dbg_trace("wait_for_step: start debug-aware recv loop");
        let poll_interval = Duration::from_millis(250);
        let mut non_debug_elapsed = Duration::ZERO;
        let mut debug_ticks = 0u32;
        let res = loop {
            match rx.recv_timeout(poll_interval) {
                Ok(state) => break Ok(state),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    break Err(std::sync::mpsc::RecvTimeoutError::Disconnected);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if crate::rust_lisp::is_currently_paused_in_debugger()
                        || crate::rust_lisp::is_debug_session_active()
                    {
                        non_debug_elapsed = Duration::ZERO;
                        debug_ticks = debug_ticks.wrapping_add(1);
                        if debug_ticks % 8 == 0 {
                            crate::rust_lisp::send_host_keepalive();
                        }
                    } else if crate::rust_lisp::is_choosing_a_file() {
                        // The dialog itself tells the host that the routine is alive.
                        non_debug_elapsed = Duration::ZERO;
                    } else {
                        non_debug_elapsed += poll_interval;
                        if non_debug_elapsed
                            >= Duration::from_millis(self.step_timeout_ms.load(Ordering::SeqCst))
                        {
                            break Err(std::sync::mpsc::RecvTimeoutError::Timeout);
                        }
                    }
                }
            }
        };
        dbg_trace(&format!("wait_for_step: recv loop returned {:?}", res));
        self.waiting_in_step.store(false, Ordering::SeqCst);
        if matches!(res, Ok(WorkerInteractiveState::Finished)) {
            if let Ok(tx) = self.ack_tx.lock() {
                let _ = tx.send(());
            }
        }

        if self.get_error().is_some() {
            dbg_trace(&format!("wait_for_step: returning Cancel due to error: {:?}", self.get_error()));
            return CommandStep::Cancel;
        }

        match res {
            Ok(WorkerInteractiveState::WaitingForInput) => {
                // Hold back only inserts of snapshot-only temporary blocks so live
                // previews stay visible across `grread` options and sub-prompts while
                // real entities still commit on each wait.
                let mut commit = self.drain_committable_entities(false);
                if commit.len() > 1 {
                    dbg_trace(&format!("wait_for_step: returning CommitMany({})", commit.len()));
                    CommandStep::CommitMany(commit)
                } else if commit.len() == 1 {
                    dbg_trace("wait_for_step: returning Commit(1)");
                    CommandStep::Commit(commit.remove(0))
                } else {
                    dbg_trace("wait_for_step: returning NeedPoint");
                    CommandStep::NeedPoint
                }
            }
            Ok(WorkerInteractiveState::Finished) => self.finished_step(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !self.is_done() => {
                // The worker is alive but has not reached its next prompt yet (slow host
                // round trips, a long computation). Ending the command here would drop it
                // while the worker still waits for input; keep the session open instead.
                dbg_trace("wait_for_step: worker still busy, keeping the step open");
                CommandStep::NeedPoint
            }
            Err(e) => {
                dbg_trace(&format!("wait_for_step: worker status channel {:?}, concluding step cleanly", e));
                if self.get_error().is_some() {
                    return CommandStep::Cancel;
                }
                let list = self.drain_committable_entities(true);
                if list.len() > 1 {
                    CommandStep::CommitManyAndEnd(list)
                } else if let Some(first) = list.into_iter().next() {
                    CommandStep::CommitAndEnd(first)
                } else {
                    CommandStep::Done
                }
            }
        }
    }

    /// The step of a routine that ended.
    fn finished_step(&self) -> CommandStep {
        if let Ok(mut list) = self.gr_modified_handles.lock() {
            list.clear();
        }
        if self.get_error().is_some() {
            return CommandStep::Cancel;
        }
        let list = self.drain_committable_entities(true);
        if list.len() > 1 {
            dbg_trace(&format!("wait_for_step: returning CommitManyAndEnd({})", list.len()));
            CommandStep::CommitManyAndEnd(list)
        } else if let Some(first) = list.into_iter().next() {
            dbg_trace("wait_for_step: returning CommitAndEnd(1)");
            CommandStep::CommitAndEnd(first)
        } else {
            let mut cmds = self.queued_commands.lock().unwrap_or_else(|e| e.into_inner());
            if !cmds.is_empty() {
                let joined = cmds.drain(..).collect::<Vec<_>>().join("\n");
                dbg_trace(&format!("wait_for_step: returning Dispatch: {}", joined));
                CommandStep::Dispatch(joined)
            } else {
                dbg_trace("wait_for_step: returning Done");
                CommandStep::Done
            }
        }
    }

    /// The step for an input that came after the routine ended. A routine that ended on a
    /// cursor move has not given its result to the host yet.
    fn ended_step(&self) -> CommandStep {
        if self.get_error().is_some() {
            return CommandStep::Cancel;
        }
        let rx = self.status_rx.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(WorkerInteractiveState::Finished) => return self.finished_step(),
                Ok(WorkerInteractiveState::WaitingForInput) => {}
                Err(_) => return CommandStep::Cancel,
            }
        }
    }

    pub fn handle_point(&self, pt: [f64; 3]) -> CommandStep {
        dbg_trace(&format!("handle_point: called with pt={:?}", pt));
        if self.is_done() || self.get_error().is_some() {
            dbg_trace(&format!("handle_point: early cancel, is_done={}, error={:?}", self.is_done(), self.get_error()));
            return self.ended_step();
        }
        if self.has_modal_dialog() {
            dbg_trace("handle_point: ignored while modal dialog is open");
            return CommandStep::NeedPoint;
        }
        let mode = {
            if let Ok(m) = self.mode.lock() {
                *m
            } else {
                InteractionMode::Point
            }
        };

        if matches!(
            mode,
            InteractionMode::Point
                | InteractionMode::PointWithText { .. }
                | InteractionMode::GrRead
                | InteractionMode::PointOrNumber
        ) {
            if let Some(step) = self.drain_stale_status() {
                return step;
            }
            let _ = self.send_response(InteractiveResponse::Point(pt));
            dbg_trace("handle_point: sent InteractiveResponse::Point to worker");
            return self.wait_for_step();
        } else if matches!(mode, InteractionMode::EntityPick | InteractionMode::EntityPickWithText) {
            let mut closest: Option<(u64, f64)> = None;
            if let Ok(guard) = self.doc_snapshot.lock() {
                if let Some(doc) = guard.as_ref() {
                    for ent in doc.entities() {
                        let d = distance_to_entity(ent, pt);
                        if d < closest.map_or(f64::MAX, |(_, min_d)| min_d) {
                            closest = Some((ent.common().handle.value(), d));
                        }
                    }
                }
            }
            if let Ok(list) = self.pending_entities.lock() {
                for ent in list.iter() {
                    let d = distance_to_entity(ent, pt);
                    if d < closest.map_or(f64::MAX, |(_, min_d)| min_d) {
                        closest = Some((ent.common().handle.value(), d));
                    }
                }
            }

            if let Some((handle, _)) = closest {
                if let Some(step) = self.drain_stale_status() {
                    return step;
                }
                let _ = self.send_response(InteractiveResponse::EntityPick { handle, pt });
                return self.wait_for_step();
            }
        } else if mode == InteractionMode::Selection {
            let mut closest: Option<(u64, f64)> = None;
            if let Ok(guard) = self.doc_snapshot.lock() {
                if let Some(doc) = guard.as_ref() {
                    for ent in doc.entities() {
                        let d = distance_to_entity(ent, pt);
                        if d < closest.map_or(f64::MAX, |(_, min_d)| min_d) {
                            closest = Some((ent.common().handle.value(), d));
                        }
                    }
                }
            }
            if let Ok(list) = self.pending_entities.lock() {
                for ent in list.iter() {
                    let d = distance_to_entity(ent, pt);
                    if d < closest.map_or(f64::MAX, |(_, min_d)| min_d) {
                        closest = Some((ent.common().handle.value(), d));
                    }
                }
            }

            if let Some((handle, _)) = closest {
                let mut should_finish = false;
                if let Ok(mut sel) = self.selection_buffer.lock() {
                    if !sel.contains(&handle) {
                        sel.push(handle);
                    }
                    if self.is_single_selection.load(Ordering::SeqCst) {
                        should_finish = true;
                    }
                }
                if should_finish {
                    if let Some(step) = self.drain_stale_status() {
                        return step;
                    }
                    let list = if let Ok(mut sel) = self.selection_buffer.lock() {
                        std::mem::take(&mut *sel)
                    } else {
                        Vec::new()
                    };
                    let _ = self.send_response(InteractiveResponse::Selection(list));
                    return self.wait_for_step();
                }
            }
        }
        CommandStep::NeedPoint
    }

    pub fn handle_object_pick(&self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        dbg_trace(&format!("handle_object_pick: called with handle={:X}, pt={:?}", handle.value(), pt));
        if self.is_done() || self.get_error().is_some() {
            dbg_trace("handle_object_pick: is_done or error, returning Cancel");
            return self.ended_step();
        }
        if self.has_modal_dialog() {
            dbg_trace("handle_object_pick: ignored while modal dialog is open");
            return CommandStep::NeedPoint;
        }

        let mode = {
            if let Ok(m) = self.mode.lock() {
                *m
            } else {
                InteractionMode::Point
            }
        };
        dbg_trace(&format!("handle_object_pick: mode={:?}", mode));

        match mode {
            InteractionMode::EntityPick | InteractionMode::EntityPickWithText => {
                if let Some(step) = self.drain_stale_status() {
                    return step;
                }
                let _ = self.send_response(InteractiveResponse::EntityPick {
                    handle: handle.value(),
                    pt,
                });
                self.wait_for_step()
            }
            InteractionMode::Selection => {
                let val = handle.value();
                let mut should_finish = false;
                if let Ok(mut sel) = self.selection_buffer.lock() {
                    if !sel.contains(&val) {
                        sel.push(val);
                    }
                    if self.is_single_selection.load(Ordering::SeqCst) {
                        should_finish = true;
                    }
                }
                if should_finish {
                    if let Some(step) = self.drain_stale_status() {
                        return step;
                    }
                    let list = if let Ok(mut sel) = self.selection_buffer.lock() {
                        std::mem::take(&mut *sel)
                    } else {
                        Vec::new()
                    };
                    let _ = self.send_response(InteractiveResponse::Selection(list));
                    return self.wait_for_step();
                }
                CommandStep::NeedPoint
            }
            InteractionMode::Point
            | InteractionMode::PointWithText { .. }
            | InteractionMode::GrRead
            | InteractionMode::PointOrNumber => {
                if let Some(step) = self.drain_stale_status() {
                    return step;
                }
                let _ = self.send_response(InteractiveResponse::Point(pt));
                self.wait_for_step()
            }
            InteractionMode::Text { .. } | InteractionMode::Number(_) => CommandStep::NeedPoint,
        }
    }

    pub fn handle_selection_complete(&self, handles: Vec<Handle>) -> CommandStep {
        dbg_trace(&format!("handle_selection_complete: received {} handles from host", handles.len()));
        if self.is_done() || self.get_error().is_some() {
            dbg_trace("handle_selection_complete: is_done or error, returning Cancel");
            return self.ended_step();
        }

        let mut should_finish = false;
        if let Ok(mut sel) = self.selection_buffer.lock() {
            for h in handles {
                let v = h.value();
                if !sel.contains(&v) {
                    sel.push(v);
                }
            }
            dbg_trace(&format!("handle_selection_complete: buffer now has {} handles", sel.len()));
            if self.is_single_selection.load(Ordering::SeqCst) && !sel.is_empty() {
                should_finish = true;
            }
        }

        if should_finish {
            dbg_trace("handle_selection_complete: single selection finished, sending to worker");
            if let Some(step) = self.drain_stale_status() {
                return step;
            }
            let list = if let Ok(mut sel) = self.selection_buffer.lock() {
                std::mem::take(&mut *sel)
            } else {
                Vec::new()
            };
            let _ = self.send_response(InteractiveResponse::Selection(list));
            return self.wait_for_step();
        }

        CommandStep::NeedPoint
    }

    pub fn handle_enter(&self) -> CommandStep {
        dbg_trace("handle_enter: called");
        if self.is_done() || self.get_error().is_some() {
            dbg_trace("handle_enter: is_done or error, returning Cancel");
            return self.ended_step();
        }
        if self.has_modal_dialog() {
            dbg_trace("handle_enter: ignored while modal dialog is open");
            return CommandStep::NeedPoint;
        }

        let mode = {
            if let Ok(m) = self.mode.lock() {
                *m
            } else {
                InteractionMode::Point
            }
        };
        dbg_trace(&format!("handle_enter: mode={:?}", mode));

        if let Some(step) = self.drain_stale_status() {
            return step;
        }
        match mode {
            InteractionMode::Selection => {
                let list = if let Ok(mut sel) = self.selection_buffer.lock() {
                    std::mem::take(&mut *sel)
                } else {
                    Vec::new()
                };
                dbg_trace(&format!("handle_enter: sending Selection with {} items to worker", list.len()));
                let _ = self.send_response(InteractiveResponse::Selection(list));
            }
            InteractionMode::Text { .. }
            | InteractionMode::Number(_)
            | InteractionMode::GrRead
            | InteractionMode::PointOrNumber
            | InteractionMode::PointWithText { .. } => {
                dbg_trace("handle_enter: sending Enter to worker");
                let _ = self.send_response(InteractiveResponse::Enter);
            }
            _ => {
                dbg_trace("handle_enter: sending Cancelled to worker");
                let _ = self.send_response(InteractiveResponse::Cancelled);
            }
        }
        self.wait_for_step()
    }

    pub fn input_kind(&self) -> ocs_plugin_api::host::InteractiveInputKind {
        match self.mode.lock().ok().map(|m| *m) {
            Some(InteractionMode::Text { free_text: true }) => {
                ocs_plugin_api::host::InteractiveInputKind::FreeText
            }
            Some(InteractionMode::Text { free_text: false }) => {
                ocs_plugin_api::host::InteractiveInputKind::SingleToken
            }
            Some(InteractionMode::Number(kind)) => {
                ocs_plugin_api::host::InteractiveInputKind::Number(kind)
            }
            Some(InteractionMode::PointOrNumber) => {
                ocs_plugin_api::host::InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Real)
            }
            Some(InteractionMode::PointWithText { number }) => {
                ocs_plugin_api::host::InteractiveInputKind::PointOrText { number }
            }
            Some(InteractionMode::GrRead | InteractionMode::EntityPickWithText) => {
                ocs_plugin_api::host::InteractiveInputKind::PointOrText { number: None }
            }
            _ => ocs_plugin_api::host::InteractiveInputKind::Point,
        }
    }

    pub fn handle_text_input(&self, text: &str) -> CommandStep {
        dbg_trace(&format!("handle_text_input: called with text={:?}", text));
        if self.is_done() || self.get_error().is_some() {
            return self.ended_step();
        }
        if self.has_modal_dialog() {
            dbg_trace("handle_text_input: ignored while modal dialog is open");
            return CommandStep::NeedPoint;
        }
        let is_text = matches!(
            self.mode.lock().ok().map(|m| *m),
            Some(
                InteractionMode::Text { .. }
                    | InteractionMode::Number(_)
                    | InteractionMode::PointOrNumber
                    | InteractionMode::PointWithText { .. }
                    | InteractionMode::GrRead
                    | InteractionMode::EntityPickWithText
            )
        );
        if !is_text {
            return CommandStep::NeedPoint;
        }
        if let Some(step) = self.drain_stale_status() {
            return step;
        }
        let _ = self.send_response(InteractiveResponse::Text(text.to_string()));
        self.wait_for_step()
    }

    pub fn add_panel_update(&self, panel_id: String, values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>) {
        if let Ok(mut list) = self.pending_panel_updates.lock() {
            list.push((panel_id, values));
        }
    }

    pub fn take_pending_panel_updates(&self) -> Vec<(String, std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>)> {
        if let Ok(mut list) = self.pending_panel_updates.lock() {
            std::mem::take(&mut *list)
        } else {
            Vec::new()
        }
    }
}

pub struct CoordinatorProxy(pub Arc<InteractiveCoordinator>);

impl InteractiveCommand for CoordinatorProxy {
    fn prompt(&self) -> String {
        self.0.prompt_str()
    }
    fn needs_object_pick(&self) -> bool {
        self.0.wants_object_pick()
    }
    fn is_selection_gathering(&self) -> bool {
        self.0.is_selection_gathering()
    }
    fn accepts_drag_selection(&self) -> bool {
        self.0.is_selection_gathering() && !self.0.is_point_only.load(Ordering::SeqCst)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        self.0.handle_selection_complete(handles)
    }
    fn selection_rejects_locked_layers(&self) -> bool {
        self.0.is_reject_locked.load(Ordering::SeqCst)
    }
    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        self.0.handle_point(pt)
    }
    fn on_object_pick(&mut self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        self.0.handle_object_pick(handle, pt)
    }
    fn on_enter(&mut self) -> CommandStep {
        self.0.handle_enter()
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<PreviewWire> {
        self.0.generate_preview_wires(pt)
    }
    fn modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        self.0.get_modal_dialog()
    }
    fn on_dialog_action(&mut self, event: ocs_plugin_api::dialog::DialogEvent) -> ocs_plugin_api::dialog::DialogActionResponse {
        self.0.handle_dialog_action(event)
    }
    fn on_dialog_response(&mut self, response: ocs_plugin_api::dialog::DialogResponse) -> CommandStep {
        self.0.handle_dialog_response(response)
    }
    fn take_pending_panel_updates(&mut self) -> Vec<(String, std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>)> {
        self.0.take_pending_panel_updates()
    }
    fn input_kind(&self) -> ocs_plugin_api::host::InteractiveInputKind {
        self.0.input_kind()
    }
    fn on_text_input(&mut self, text: &str) -> CommandStep {
        self.0.handle_text_input(text)
    }
}

impl Drop for CoordinatorProxy {
    fn drop(&mut self) {
        if !self.0.is_done() {
            self.0.cancelled.store(true, Ordering::SeqCst);
            let _ = self.0.send_response(InteractiveResponse::Cancelled);
            self.0.notify_finished();
        }
    }
}

pub struct LispInteractiveBridge {
    pub coordinator: Arc<InteractiveCoordinator>,
    pub rx: Mutex<Receiver<InteractiveResponse>>,
    has_started: Mutex<bool>,
    base_handle: u64,
    next_offset: AtomicU64,
    /// `next_offset` when the host last gave out handles itself.
    host_offset: AtomicU64,
    /// The dialog event whose handler runs now: the host waits for the answer.
    dialog_reply: Mutex<Option<Sender<ocs_plugin_api::dialog::DialogActionResponse>>>,
    pub doc_snapshot: Arc<Mutex<Option<CadDocument>>>,
}

pub type PythonInteractiveBridge = LispInteractiveBridge;

impl LispInteractiveBridge {
    pub fn new(
        initial_prompt: String,
        mode: InteractionMode,
        base_handle: u64,
        doc_snapshot: Option<CadDocument>,
    ) -> (Arc<Self>, Box<dyn InteractiveCommand>) {
        let (tx, rx) = channel();
        let (status_tx, status_rx) = channel();
        let snapshot_arc = Arc::new(Mutex::new(doc_snapshot));
        let coordinator = Arc::new(InteractiveCoordinator::new(
            initial_prompt,
            mode,
            tx,
            status_tx,
            status_rx,
            Arc::clone(&snapshot_arc),
        ));
        let bridge = Arc::new(LispInteractiveBridge {
            coordinator: Arc::clone(&coordinator),
            rx: Mutex::new(rx),
            has_started: Mutex::new(false),
            base_handle,
            next_offset: AtomicU64::new(0),
            host_offset: AtomicU64::new(0),
            dialog_reply: Mutex::new(None),
            doc_snapshot: snapshot_arc,
        });
        (bridge, Box::new(CoordinatorProxy(coordinator)))
    }

    pub fn new_with_dialog(
        initial_prompt: String,
        base_handle: u64,
        doc_snapshot: Option<CadDocument>,
        dialog: ocs_plugin_api::dialog::DialogDef,
    ) -> (Arc<Self>, Box<dyn InteractiveCommand>) {
        let (tx, rx) = channel();
        let (status_tx, status_rx) = channel();
        let snapshot_arc = Arc::new(Mutex::new(doc_snapshot));
        let coordinator = Arc::new(InteractiveCoordinator::new(
            initial_prompt,
            InteractionMode::Point,
            tx,
            status_tx,
            status_rx,
            Arc::clone(&snapshot_arc),
        ));
        coordinator.set_modal_dialog(Some(dialog));
        let bridge = Arc::new(LispInteractiveBridge {
            coordinator: Arc::clone(&coordinator),
            rx: Mutex::new(rx),
            has_started: Mutex::new(false),
            base_handle,
            next_offset: AtomicU64::new(0),
            host_offset: AtomicU64::new(0),
            dialog_reply: Mutex::new(None),
            doc_snapshot: snapshot_arc,
        });
        (bridge, Box::new(CoordinatorProxy(coordinator)))
    }

    pub fn query_layer_locked(&self, layer_name: &str) -> bool {
        if let Ok(guard) = self.doc_snapshot.lock() {
            if let Some(doc) = guard.as_ref() {
                if let Some(layer) = doc.layers.get(layer_name) {
                    return layer.is_locked();
                }
            }
        }
        false
    }

    pub fn query_entity<R>(&self, handle: u64, f: impl FnOnce(&EntityType) -> R) -> Option<R> {
        if let Ok(list) = self.coordinator.pending_entities.lock() {
            if let Ok(mut idx_map) = self.coordinator.pending_index.lock() {
                if let Some(idx) = InteractiveCoordinator::lookup_pending_slot(
                    &list,
                    &mut idx_map,
                    Handle::new(handle),
                ) {
                    if let Some(ent) = list.get(idx) {
                        return Some(f(ent));
                    }
                }
            } else if let Some(ent) = list.iter().find(|e| e.common().handle.value() == handle) {
                return Some(f(ent));
            }
        }
        if let Ok(guard) = self.doc_snapshot.lock() {
            if let Some(doc) = guard.as_ref() {
                if let Some(ent) = doc.get_entity(Handle::new(handle)) {
                    return Some(f(ent));
                }
            }
        }
        None
    }

    pub fn allocate_handle(&self) -> Handle {
        let offset = self.next_offset.fetch_add(1, Ordering::SeqCst);
        Handle::new(self.base_handle.saturating_add(offset))
    }

    /// Whether entities were given handles the host does not know about yet.
    pub fn has_uncommitted_handles(&self) -> bool {
        self.next_offset.load(Ordering::SeqCst) != self.host_offset.load(Ordering::SeqCst)
    }

    /// The host gave out handles up to `next` itself: continue from there.
    pub fn reserve_handles_below(&self, next: u64) {
        let offset = next.saturating_sub(self.base_handle);
        self.next_offset.fetch_max(offset, Ordering::SeqCst);
        self.host_offset.store(self.next_offset.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    pub fn add_pending_entity(&self, mut entity: EntityType) -> u64 {
        // An INSERT's attributes take handles from the same reserved range: the host
        // gave them its next free handles, which the later pending entities already
        // held (IncArray copies: ATTRIB and INSERT with one handle). They and the
        // SEQEND (the writer reused the first attribute's handle) are allocated
        // before the INSERT: the host moves its handle seed past a committed
        // entity's own handle only, so the INSERT has to hold the highest one, or
        // objects made later (the scale list on save) reused the SEQEND's handle.
        if let EntityType::Insert(ins) = &mut entity {
            for a in ins.attributes.iter_mut() {
                let ah = self.allocate_handle();
                if !ah.is_null() {
                    a.common.handle = ah;
                }
            }
            if !ins.attributes.is_empty() {
                let sh = self.allocate_handle();
                if !sh.is_null() {
                    ins.seqend_handle = Some(sh);
                }
            }
        }
        let handle = self.allocate_handle();
        if !handle.is_null() {
            entity.as_entity_mut().set_handle(handle);
        }
        let val = entity.common().handle.value();
        if let Ok(mut list) = self.coordinator.pending_entities.lock() {
            let idx = list.len();
            let ent_handle = entity.common().handle;
            list.push(entity.clone());
            if let Ok(mut map) = self.coordinator.pending_index.lock() {
                map.insert(ent_handle, idx);
            }
        }
        if let Ok(mut guard) = self.doc_snapshot.lock() {
            if let Some(doc) = guard.as_mut() {
                let name = entity.common().layer.trim();
                if !name.is_empty() && name != "0" && !doc.layers.contains(name) {
                    let mut l = ocs_plugin_api::host::codec::tables::Layer::new(name);
                    l.handle = doc.allocate_handle();
                    let _ = doc.layers.add(l);
                }
                let _ = doc.add_entity(entity);
            }
        }
        val
    }


    fn check_advance_step(&self) {
        self.coordinator.commit_gr_frame();
        if self.coordinator.answered_move.swap(false, Ordering::SeqCst) {
            return;
        }
        let mut started = self.has_started.lock().unwrap_or_else(|e| e.into_inner());
        if *started {
            self.coordinator.notify_waiting_for_input();
        } else {
            *started = true;
        }
    }

    fn switch_focus_to_cad_for_input(&self) -> bool {
        let active = crate::rust_lisp::is_currently_paused_in_debugger()
            || crate::rust_lisp::was_paused_during_task()
            || crate::rust_lisp::is_debug_task_running();
        if active {
            crate::ide::server::broadcast_to_ide(&crate::ide::protocol::PluginToIde::FocusCad);
            crate::ide::server::force_foreground_cad();
        }
        active
    }

    fn restore_focus_to_ide_after_input(&self, had_debug_session: bool) {
        if had_debug_session && crate::rust_lisp::is_currently_paused_in_debugger() {
            let _ = crate::ide::server::focus_or_check_alive();
            crate::ide::server::force_foreground_ocide();
        }
    }

    pub fn set_rubber_band(&self, spec: RubberBandSpec) {
        self.coordinator.set_rubber_band(spec);
    }

    /// The user's answer. After Esc there is nobody left to ask.
    fn receive(
        &self,
        rx: &Receiver<InteractiveResponse>,
    ) -> Result<InteractiveResponse, std::sync::mpsc::RecvError> {
        if self.coordinator.cancelled.load(Ordering::SeqCst) {
            return Ok(InteractiveResponse::Cancelled);
        }
        // The host cannot ask for input while it waits for a dialog event's answer.
        if self.dialog_reply().is_some() {
            return Ok(InteractiveResponse::Cancelled);
        }
        rx.recv()
    }

    /// The error a script gets when the user pressed Esc at its prompt.
    pub fn check_cancelled(&self) -> Result<(), String> {
        if self.coordinator.cancelled.load(Ordering::SeqCst) {
            Err(lisp_core::FUNCTION_CANCELLED.to_string())
        } else {
            Ok(())
        }
    }

    pub fn get_point(&self, prompt: Option<&str>) -> Option<[f64; 3]> {
        self.get_point_with_rubber_band(prompt, None)
    }

    pub fn get_point_with_rubber_band(
        &self,
        prompt: Option<&str>,
        rubber_band: Option<RubberBandSpec>,
    ) -> Option<[f64; 3]> {
        if let Some(p) = prompt {
            self.coordinator.set_prompt(p.to_string());
        }
        self.coordinator.set_mode(InteractionMode::Point);
        if let Some(rb) = rubber_band {
            self.coordinator.set_rubber_band(rb);
        }
        self.check_advance_step();

        dbg_trace(&format!("get_point_with_rubber_band: prompt={:?}, waiting on rx.recv()...", prompt));
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::Point(pt)) => {
                dbg_trace(&format!("get_point_with_rubber_band: got Point({:?})", pt));
                Some(pt)
            }
            other => {
                dbg_trace(&format!("get_point_with_rubber_band: got other response: {:?}", other));
                None
            }
        };
        drop(rx);
        self.coordinator.set_rubber_band(RubberBandSpec::None);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    /// A point, or typed text such as a number (see
    /// [`InteractionMode::PointOrNumber`]); `None` when cancelled.
    pub fn get_point_or_text(&self, prompt: &str, rubber_band: Option<RubberBandSpec>) -> Option<PointOrText> {
        if !prompt.is_empty() {
            self.coordinator.set_prompt(prompt.to_string());
        }
        self.coordinator.set_mode(InteractionMode::PointOrNumber);
        if let Some(rb) = rubber_band {
            self.coordinator.set_rubber_band(rb);
        }
        self.check_advance_step();
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::Point(pt)) => Some(PointOrText::Point(pt)),
            Ok(InteractiveResponse::Text(text)) => Some(PointOrText::Text(text)),
            Ok(InteractiveResponse::Enter) => Some(PointOrText::Text(String::new())),
            _ => None,
        };
        drop(rx);
        self.coordinator.set_rubber_band(RubberBandSpec::None);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    pub fn get_point_or_text_with_rubber_band(
        &self,
        prompt: Option<&str>,
        rubber_band: Option<RubberBandSpec>,
        number: Option<ocs_plugin_api::host::NumberKind>,
    ) -> PointOrTextResult {
        if let Some(p) = prompt {
            self.coordinator.set_prompt(p.to_string());
        }
        self.coordinator.set_mode(InteractionMode::PointWithText { number });
        if let Some(rb) = rubber_band {
            self.coordinator.set_rubber_band(rb);
        }
        self.check_advance_step();

        dbg_trace(&format!("get_point_or_text_with_rubber_band: prompt={:?}, waiting...", prompt));
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::Point(pt)) => PointOrTextResult::Point(pt),
            Ok(InteractiveResponse::Text(s)) => PointOrTextResult::Text(s),
            Ok(InteractiveResponse::Enter) => PointOrTextResult::Enter,
            _ => PointOrTextResult::Cancelled,
        };
        drop(rx);
        self.coordinator.set_rubber_band(RubberBandSpec::None);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    pub fn get_entity(&self, prompt: Option<&str>) -> Option<(u64, [f64; 3])> {
        match self.get_entity_or_text(prompt, false) {
            EntityPickResult::Picked(handle, pt) => Some((handle, pt)),
            _ => None,
        }
    }

    pub fn get_entity_or_text(&self, prompt: Option<&str>, allow_text: bool) -> EntityPickResult {
        if let Some(p) = prompt {
            self.coordinator.set_prompt(p.to_string());
        }
        self.coordinator.set_mode(if allow_text {
            InteractionMode::EntityPickWithText
        } else {
            InteractionMode::EntityPick
        });
        self.check_advance_step();

        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::EntityPick { handle, pt }) => EntityPickResult::Picked(handle, pt),
            Ok(InteractiveResponse::Text(t)) => EntityPickResult::Text(t),
            Ok(InteractiveResponse::Enter) => EntityPickResult::Enter,
            _ => EntityPickResult::Cancelled,
        };
        drop(rx);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    pub fn get_selection(&self, prompt: Option<&str>) -> Option<Vec<u64>> {
        if let Some(p) = prompt {
            self.coordinator.set_prompt(p.to_string());
        }
        self.coordinator.set_mode(InteractionMode::Selection);
        self.check_advance_step();

        dbg_trace(&format!("get_selection: prompt={:?}, waiting on rx.recv()...", prompt));
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::Selection(list)) => {
                dbg_trace(&format!("get_selection: got Selection with {} items", list.len()));
                Some(list)
            }
            Ok(InteractiveResponse::EntityPick { handle, .. }) => {
                dbg_trace(&format!("get_selection: got EntityPick with handle {:X}", handle));
                Some(vec![handle])
            }
            other => {
                dbg_trace(&format!("get_selection: got other response: {:?}", other));
                None
            }
        };
        drop(rx);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    /// A dialog event's handler runs now: the host waits for its answer.
    pub fn in_dialog_event(&self) -> bool {
        self.dialog_reply().is_some()
    }

    fn dialog_reply(&self) -> std::sync::MutexGuard<'_, Option<Sender<ocs_plugin_api::dialog::DialogActionResponse>>> {
        self.dialog_reply.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn show_dialog_interactive<F>(
        &self,
        mut dialog: ocs_plugin_api::dialog::DialogDef,
        mut action_handler: F,
    ) -> ocs_plugin_api::dialog::DialogResponse
    where
        F: FnMut(ocs_plugin_api::dialog::DialogEvent) -> ocs_plugin_api::dialog::DialogActionResponse,
    {
        use ocs_plugin_api::dialog::{DialogActionResponse, DialogResponse};
        DIALOGS_SHOWN.fetch_add(1, Ordering::SeqCst);
        // Opened by another dialog's handler: this dialog takes that one's place in
        // the host, as the answer to the event.
        let outer = self.dialog_reply().take();
        if let Some(reply) = outer {
            let _ = reply.send(DialogActionResponse::ReplaceDialog(Box::new(dialog.clone())));
        } else {
            self.coordinator.set_modal_dialog(Some(dialog.clone()));
            self.check_advance_step();
        }

        let debug_active = self.switch_focus_to_cad_for_input();
        let res = loop {
            let received = {
                let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
                self.receive(&rx)
            };
            match received {
                Ok(InteractiveResponse::DialogAction { event, resp_tx }) => {
                    let values = event.current_values.clone();
                    *self.dialog_reply() = Some(resp_tx);
                    let resp = action_handler(event);
                    let reply = self.dialog_reply().take();
                    match &resp {
                        DialogActionResponse::UpdateValues(new) => set_dialog_defaults(&mut dialog, new),
                        DialogActionResponse::ReplaceDialog(new) => dialog = (**new).clone(),
                        _ => {}
                    }
                    if let Some(reply) = reply {
                        let _ = reply.send(resp);
                        continue;
                    }
                    // The handler showed a dialog of its own, and the host has closed
                    // it: this one is no longer on screen.
                    match resp {
                        DialogActionResponse::Submit => break DialogResponse::Submitted(values),
                        DialogActionResponse::Close => break DialogResponse::Cancelled,
                        DialogActionResponse::ReplaceDialog(_) => {}
                        DialogActionResponse::UpdateValues(new) => {
                            set_dialog_defaults(&mut dialog, &values);
                            set_dialog_defaults(&mut dialog, &new);
                        }
                        DialogActionResponse::None => set_dialog_defaults(&mut dialog, &values),
                    }
                    self.coordinator.set_modal_dialog(Some(dialog.clone()));
                    self.check_advance_step();
                }
                Ok(InteractiveResponse::Dialog(resp)) => break resp,
                Ok(InteractiveResponse::Cancelled) | Err(_) => break DialogResponse::Cancelled,
                Ok(_) => {
                    // Ignore stray non-dialog inputs while a modal dialog is active.
                }
            }
        };
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    pub fn show_dialog(&self, mut dialog: ocs_plugin_api::dialog::DialogDef) -> ocs_plugin_api::dialog::DialogResponse {
        // Without a reactive callback there is no validator to return Submit,
        // so clear validate_on_submit to prevent OK from stalling the dialog.
        dialog.validate_on_submit = false;
        self.show_dialog_interactive(dialog, |_| ocs_plugin_api::dialog::DialogActionResponse::None)
    }

    pub fn get_text(&self, prompt: &str, free_text: bool) -> Option<String> {
        self.get_text_in(prompt, InteractionMode::Text { free_text })
    }

    /// As [`Self::get_text`], at a step of `mode` (text or a number).
    pub fn get_text_in(&self, prompt: &str, mode: InteractionMode) -> Option<String> {
        if !prompt.is_empty() {
            self.coordinator.set_prompt(prompt.to_string());
        }
        self.coordinator.set_mode(mode);
        self.check_advance_step();

        dbg_trace(&format!(
            "get_text: prompt={:?}, mode={:?}, waiting on rx.recv()...",
            prompt, mode
        ));
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::Text(text)) => Some(text),
            Ok(InteractiveResponse::Enter) => Some(String::new()),
            _ => None,
        };
        drop(rx);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }

    pub fn finish(&self) {
        self.coordinator.notify_finished();
    }

    pub fn fail(&self, err: &str) {
        self.coordinator.notify_error(err.to_string());
    }

    pub fn add_pending_panel_update(&self, panel_id: String, values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>) {
        self.coordinator.add_panel_update(panel_id, values);
    }

    pub fn queue_command(&self, cmd: String) {
        self.coordinator.queue_command(cmd);
    }

    pub fn set_single_selection(&self, single: bool) {
        self.coordinator.set_single_selection(single);
    }

    pub fn set_reject_locked(&self, reject: bool) {
        self.coordinator.set_reject_locked(reject);
    }

    pub fn set_point_only(&self, point_only: bool) {
        self.coordinator.set_point_only(point_only);
    }

    pub fn set_mode_flags(&self, reject_locked: bool, single_select: bool, point_only: bool) {
        self.coordinator.set_mode_flags(reject_locked, single_select, point_only);
    }

    pub fn push_gr_vector(&self, wire: PreviewWire) {
        self.coordinator.push_gr_vector(wire);
    }

    pub fn clear_gr_vectors(&self) {
        self.coordinator.clear_gr_vectors();
    }

    pub fn gr_read(&self, track: bool) -> Option<lisp_cad::GrReadEvent> {
        self.coordinator.set_prompt(String::new());
        self.coordinator.set_mode(InteractionMode::GrRead);
        self.coordinator.gr_track_cursor.store(track, Ordering::SeqCst);
        self.check_advance_step();
        let debug_active = self.switch_focus_to_cad_for_input();
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let res = match self.receive(&rx) {
            Ok(InteractiveResponse::CursorMove(pt)) => {
                self.coordinator.answered_move.store(true, Ordering::SeqCst);
                Some(lisp_cad::GrReadEvent::CursorMove(pt))
            }
            Ok(InteractiveResponse::Point(pt)) => Some(lisp_cad::GrReadEvent::PointClick(pt)),
            Ok(InteractiveResponse::Enter) => Some(lisp_cad::GrReadEvent::Key(13)),
            Ok(InteractiveResponse::Text(t)) => {
                let code = t.chars().next().map(|c| c as i64).unwrap_or(13);
                Some(lisp_cad::GrReadEvent::Key(code))
            }
            _ => None,
        };
        self.coordinator.gr_track_cursor.store(false, Ordering::SeqCst);
        drop(rx);
        self.restore_focus_to_ide_after_input(debug_active);
        res
    }
}

static DIALOGS_SHOWN: AtomicU64 = AtomicU64::new(0);

/// How many dialogs scripts have shown.
pub fn dialogs_shown() -> u64 {
    DIALOGS_SHOWN.load(Ordering::SeqCst)
}

/// Write `values` into the dialog's definition, for when it is opened again.
fn set_dialog_defaults(
    dialog: &mut ocs_plugin_api::dialog::DialogDef,
    values: &std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
) {
    for row in &mut dialog.rows {
        set_control_defaults(&mut row.controls, values);
    }
}

fn set_control_defaults(
    controls: &mut [ocs_plugin_api::dialog::DialogControl],
    values: &std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
) {
    use ocs_plugin_api::dialog::{DialogControl as C, DialogValue as V};
    for control in controls {
        match control {
            C::Row { controls, .. } | C::Column { controls, .. } => {
                set_control_defaults(controls, values);
                continue;
            }
            C::Fields { id, controls, .. } => {
                set_control_defaults(controls, values);
                if let Some(V::Fields(inner)) = values.get(id) {
                    set_control_defaults(controls, inner);
                }
                continue;
            }
            _ => {}
        }
        let Some(value) = control.id().and_then(|id| values.get(id)) else { continue };
        match (control, value) {
            (C::Text { default, .. } | C::Password { default, .. }, V::Text(v)) => default.clone_from(v),
            (C::Label { text, .. }, V::Text(v)) => text.clone_from(v),
            (C::Number { default, .. } | C::Slider { default, .. }, V::Number(v)) => *default = *v,
            (C::Checkbox { default, .. }, V::Bool(v)) => *default = *v,
            (C::Color { default, .. }, V::Color(v)) => *default = *v,
            (C::FilePicker { default_path, .. } | C::FolderPicker { default_path, .. }, V::FilePath(v)) => {
                default_path.clone_from(v)
            }
            (C::Table { rows, .. }, V::Table(v)) => rows.clone_from(v),
            (C::Choice { default_index, .. } | C::RadioGroup { default_index, .. }, V::Choice { index, .. }) => {
                *default_index = *index
            }
            (
                C::Choice { options, default_index, .. } | C::RadioGroup { options, default_index, .. },
                V::ChoiceOptions { options: new, selected_index },
            ) => {
                options.clone_from(new);
                *default_index = *selected_index;
            }
            (C::ListBox { default_selected, .. }, V::Choice { index, .. }) => *default_selected = vec![*index],
            (C::ListBox { default_selected, .. }, V::MultiChoice { indices, .. }) => default_selected.clone_from(indices),
            (C::ListBox { options, default_selected, .. }, V::ChoiceOptions { options: new, selected_index }) => {
                options.clone_from(new);
                *default_selected = vec![*selected_index];
            }
            _ => {}
        }
    }
}

static TAB_SELECTIONS: Mutex<std::collections::BTreeMap<u64, Vec<u64>>> =
    Mutex::new(std::collections::BTreeMap::new());

pub fn update_selection_for_tab(tab_id: u64, handles: Vec<u64>) {
    let mut map = TAB_SELECTIONS.lock().unwrap_or_else(|e| e.into_inner());
    map.insert(tab_id, handles);
}

pub fn get_cached_selection_for_tab(tab_id: u64) -> Vec<u64> {
    TAB_SELECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&tab_id)
        .cloned()
        .unwrap_or_default()
}

pub fn clear_selection_for_tab(tab_id: u64) {
    TAB_SELECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&tab_id);
}

pub fn update_selection(handles: Vec<u64>) {
    update_selection_for_tab(crate::context::get_active_tab_id(), handles);
}

pub fn get_cached_selection() -> Vec<u64> {
    get_cached_selection_for_tab(crate::context::get_active_tab_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slow_worker_step_keeps_session_open() {
        // A worker that needs longer than the step wait to reach its next prompt (nested host
        // round trips between two inputs) must not end the command: the host would drop it
        // while the worker still waits for input (bug 247).
        let (bridge, _cmd_box) = LispInteractiveBridge::new(
            "Pick point: ".to_string(),
            InteractionMode::Point,
            100,
            None,
        );
        bridge.coordinator.set_step_timeout(Duration::from_millis(300));
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            let first = worker.get_point(Some("First: "));
            std::thread::sleep(Duration::from_millis(1500));
            let second = worker.get_point(Some("Second: "));
            (first, second)
        });
        // The worker's first prompt
        assert!(matches!(bridge.coordinator.wait_for_step(), CommandStep::NeedPoint));
        let step = bridge.coordinator.handle_point([1.0, 2.0, 0.0]);
        assert!(
            matches!(step, CommandStep::NeedPoint),
            "slow worker must keep the session open, got {:?}",
            match step {
                CommandStep::Done => "Done",
                CommandStep::Cancel => "Cancel",
                _ => "Other",
            }
        );
        // The session is still alive: the next point reaches the worker.
        let step = bridge.coordinator.handle_point([3.0, 4.0, 0.0]);
        assert!(!matches!(step, CommandStep::Cancel | CommandStep::Done));
        let (first, second) = handle.join().unwrap();
        assert_eq!(first, Some([1.0, 2.0, 0.0]));
        assert_eq!(second, Some([3.0, 4.0, 0.0]));
    }

    /// `getdist`'s step takes a click or typed text: the host offers the
    /// typed number to the plugin (a Number step) instead of turning it into
    /// a point, so one typed distance answers the prompt.
    #[test]
    fn test_point_or_number_step_takes_a_point_or_typed_text() {
        let (bridge, _cmd_box) = LispInteractiveBridge::new(String::new(), InteractionMode::Point, 100, None);
        bridge.coordinator.set_step_timeout(Duration::from_millis(300));
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            let typed = worker.get_point_or_text("Distance: ", None);
            let clicked = worker.get_point_or_text("Distance: ", None);
            let entered = worker.get_point_or_text("Distance: ", None);
            (typed, clicked, entered)
        });
        assert!(matches!(bridge.coordinator.wait_for_step(), CommandStep::NeedPoint));
        assert_eq!(
            bridge.coordinator.input_kind(),
            ocs_plugin_api::host::InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Real)
        );
        bridge.coordinator.handle_text_input("1000");
        bridge.coordinator.handle_point([3.0, 4.0, 0.0]);
        bridge.coordinator.handle_enter();
        let (typed, clicked, entered) = handle.join().unwrap();
        assert_eq!(typed, Some(PointOrText::Text("1000".into())));
        assert_eq!(clicked, Some(PointOrText::Point([3.0, 4.0, 0.0])));
        assert_eq!(entered, Some(PointOrText::Text(String::new())));
    }

    #[test]
    fn test_wait_for_step_does_not_timeout_while_debug_paused() {
        let (bridge, _cmd_box) = LispInteractiveBridge::new(
            "Pick point: ".to_string(),
            InteractionMode::Point,
            100,
            None,
        );
        // Mark first prompt started
        bridge.check_advance_step();

        let pause_guard = crate::rust_lisp::DebugPauseGuard::enter();
        let bridge_worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            // Sleep 3.4s (> 3.0s normal timeout) while paused in debugger
            std::thread::sleep(Duration::from_millis(3400));
            drop(pause_guard);
            bridge_worker.coordinator.notify_waiting_for_input();
        });

        let step = bridge.coordinator.wait_for_step();
        handle.join().unwrap();
        assert!(
            matches!(step, CommandStep::NeedPoint),
            "wait_for_step should not time out while paused in debugger, got {:?}",
            match step {
                CommandStep::NeedPoint => "NeedPoint",
                CommandStep::Done => "Done",
                CommandStep::Cancel => "Cancel",
                _ => "Other",
            }
        );
    }

    /// IncArray copies blocks with entmakex INSERT/ATTRIB/SEQEND inside a command: the
    /// attributes and SEQEND of each pending INSERT must take handles of their own, not ones
    /// the next pending INSERT already holds (ATTRIB and INSERT shared a handle).
    #[test]
    fn test_pending_insert_attributes_and_seqend_get_unique_handles() {
        use ocs_plugin_api::host::codec::entities::{AttributeEntity, Insert};
        let (bridge, _cmd) = LispInteractiveBridge::new(String::new(), InteractionMode::Point, 100, None);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..3 {
            let mut ins = Insert::new("B", ocs_plugin_api::host::codec::types::Vector3::new(0.0, 0.0, 0.0));
            ins.attributes.push(AttributeEntity::new("N".into(), "1".into()));
            ins.attributes.push(AttributeEntity::new("P".into(), "5 kW".into()));
            let h = bridge.add_pending_entity(EntityType::Insert(Box::new(ins)));
            assert!(seen.insert(h), "INSERT handle {h:x} used twice");
        }
        let list = bridge.coordinator.pending_entities.lock().unwrap().clone();
        for e in &list {
            let EntityType::Insert(ins) = e else { panic!("not an INSERT") };
            for a in &ins.attributes {
                let v = a.common.handle.value();
                assert!(v != 0 && seen.insert(v), "attribute handle {v:x} null or used twice");
            }
            let sq = ins.seqend_handle.map(|h| h.value()).unwrap_or(0);
            assert!(sq != 0 && seen.insert(sq), "SEQEND handle {sq:x} null or used twice");
            // The host moves its seed past the INSERT's own handle only.
            let top = ins.common.handle.value();
            assert!(
                ins.attributes.iter().all(|a| a.common.handle.value() < top) && sq < top,
                "INSERT {top:x} must hold the highest handle of its attributes and SEQEND"
            );
        }
    }

    /// Drives one `(grread t)` loop the way IncArray does: per move `redraw`, a new pending copy,
    /// a `grvecs` guide, then the next grread. The host's cursor move must get the copy outline and
    /// the guide of THAT move, and never a frame where the guide is missing.
    #[test]
    fn test_grread_loop_preview_shows_pending_entities_and_guide_without_flicker() {
        use ocs_plugin_api::host::codec::entities::Line;
        let (bridge, cmd_box) = LispInteractiveBridge::new(String::new(), InteractionMode::Point, 100, None);
        let worker = Arc::clone(&bridge);
        let t = std::thread::spawn(move || {
            let mut n = 0;
            loop {
                match worker.gr_read(true) {
                    Some(lisp_cad::GrReadEvent::CursorMove(p)) => {
                        worker.clear_gr_vectors();
                        // The previous copy is deleted and a new one made (entdel + entmakex).
                        if let Ok(mut l) = worker.coordinator.pending_entities.lock() {
                            l.clear();
                        }
                        worker.add_pending_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, p[0], p[1], 0.0)));
                        n += 1;
                        // Slow enough to expose a host that reads the vectors without waiting.
                        std::thread::sleep(Duration::from_millis(15));
                        worker.push_gr_vector(PreviewWire::line([0.0; 3], [p[0], p[1], 0.0], Some([0.35, 0.65, 1.0, 1.0])));
                    }
                    _ => return n,
                }
            }
        });
        let mut cmd = cmd_box;
        // Wait for the worker's first grread.
        let t0 = std::time::Instant::now();
        while bridge.coordinator.gr_frame.load(Ordering::SeqCst) == 0 && t0.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
        for i in 1..=5 {
            let x = i as f64 * 10.0;
            let frame = bridge.coordinator.gr_frame.load(Ordering::SeqCst);
            let asked = std::time::Instant::now();
            let wires = cmd.on_cursor_move([x, 0.0, 0.0]);
            // The host waits 60 ms at most. On a busy machine the worker can be later than that:
            // the earlier frame is right then, and the next move starts once this one is drawn.
            if asked.elapsed() >= Duration::from_millis(60) {
                let late = std::time::Instant::now();
                while bridge.coordinator.gr_frame.load(Ordering::SeqCst) == frame && late.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                continue;
            }
            let ends: Vec<[f64; 3]> = wires
                .iter()
                .filter_map(|w| match w {
                    PreviewWire::Polyline { points, .. } if points.len() == 2 => Some(points[1]),
                    _ => None,
                })
                .collect();
            assert_eq!(ends.len(), 2, "move {i}: guide vector and copy outline expected, got {wires:?}");
            assert!(ends.iter().all(|e| (e[0] - x).abs() < 1e-9), "move {i}: stale frame {ends:?}");
        }
        // End the worker's grread loop with an Enter key, then wait for it with a limit so that a
        // regression fails the test instead of blocking it.
        if let Ok(tx) = bridge.coordinator.tx.lock() {
            let _ = tx.send(InteractiveResponse::Enter);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !t.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(t.is_finished(), "worker did not leave its grread loop");
        assert_eq!(t.join().unwrap(), 5);
        drop(cmd);
    }

    /// A worker that previews one line per move in a `(grread t)` loop, as array routines do, and
    /// ends on a click, on Enter, or (`end_on_move`) on a move beyond x = 100.
    fn preview_until_click(
        end_on_move: bool,
    ) -> (Arc<LispInteractiveBridge>, Box<dyn InteractiveCommand>, std::thread::JoinHandle<Option<lisp_cad::GrReadEvent>>) {
        use ocs_plugin_api::host::codec::entities::Line;
        let (bridge, cmd) = LispInteractiveBridge::new("Old prompt: ".into(), InteractionMode::Point, 100, None);
        let worker = Arc::clone(&bridge);
        let thread = std::thread::spawn(move || {
            worker.get_point(Some("Old prompt: "));
            let last = loop {
                match worker.gr_read(true) {
                    Some(lisp_cad::GrReadEvent::CursorMove(p)) => {
                        if let Ok(mut l) = worker.coordinator.pending_entities.lock() {
                            l.clear();
                        }
                        worker.add_pending_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, p[0], p[1], 0.0)));
                        if end_on_move && p[0] > 100.0 {
                            break None;
                        }
                    }
                    other => break other,
                }
            };
            worker.finish();
            last
        });
        (bridge, cmd, thread)
    }

    #[test]
    fn the_click_that_ends_a_grread_preview_ends_the_command() {
        let (_bridge, mut cmd, thread) = preview_until_click(false);
        assert!(matches!(cmd.on_point([0.0; 3]), CommandStep::NeedPoint));
        assert_eq!(cmd.prompt(), "", "grread has no prompt of its own");
        for i in 1..=5 {
            cmd.on_cursor_move([i as f64 * 10.0, 0.0, 0.0]);
        }
        let step = cmd.on_point([50.0, 0.0, 0.0]);
        assert!(matches!(step, CommandStep::CommitAndEnd(_)), "the end click was answered with an earlier move's step");
        assert!(matches!(thread.join().unwrap(), Some(lisp_cad::GrReadEvent::PointClick(_))));
    }

    #[test]
    fn enter_reaches_grread_as_a_key() {
        let (_bridge, mut cmd, thread) = preview_until_click(false);
        cmd.on_point([0.0; 3]);
        cmd.on_cursor_move([10.0, 0.0, 0.0]);
        assert!(matches!(cmd.on_enter(), CommandStep::CommitAndEnd(_)));
        assert!(matches!(thread.join().unwrap(), Some(lisp_cad::GrReadEvent::Key(13))));
    }

    /// The host asks for no step on a move, so the next input gets the result of a routine
    /// that ended on one.
    #[test]
    fn a_routine_that_ends_on_a_move_keeps_its_result() {
        let (_bridge, mut cmd, thread) = preview_until_click(true);
        cmd.on_point([0.0; 3]);
        cmd.on_cursor_move([200.0, 0.0, 0.0]);
        thread.join().unwrap();
        assert!(matches!(cmd.on_point([200.0, 0.0, 0.0]), CommandStep::CommitAndEnd(_)));
        assert!(matches!(cmd.on_point([200.0, 0.0, 0.0]), CommandStep::Cancel));
    }

    #[test]
    fn test_preview_follows_bulge_base_point_and_mirror() {
        use ocs_plugin_api::host::codec::entities::{Arc as ArcEntity, Insert, LwPolyline};
        use ocs_plugin_api::host::codec::types::{Vector2, Vector3};
        use ocs_plugin_api::host::codec::tables::BlockRecord;
        let points = |e: &EntityType, doc: Option<&CadDocument>| {
            let mut out = Vec::new();
            entity_preview_wires(e, doc, 0, &mut out);
            match out.as_slice() {
                [PreviewWire::Polyline { points, .. }] => points.clone(),
                other => panic!("one polyline expected, got {other:?}"),
            }
        };
        let near = |p: &[f64; 3], x: f64, y: f64| (p[0] - x).abs() < 1e-9 && (p[1] - y).abs() < 1e-9;

        // A bulge of 1 from (0,0) to (10,0) is the half circle below the chord.
        let mut pl = LwPolyline::new();
        pl.add_point_with_bulge(Vector2::new(0.0, 0.0), 1.0);
        pl.add_point(Vector2::new(10.0, 0.0));
        let pts = points(&EntityType::LwPolyline(pl), None);
        assert!(near(&pts[0], 0.0, 0.0) && near(pts.last().unwrap(), 10.0, 0.0), "{pts:?}");
        assert!(pts.iter().any(|p| near(p, 5.0, -5.0)), "{pts:?}");

        // A quarter arc in a block with a base point, inserted mirrored in X.
        let mut doc = CadDocument::new();
        let mut rec = BlockRecord::new("B");
        rec.base_point = Vector3::new(1.0, 2.0, 0.0);
        rec.handle = doc.allocate_handle();
        let owner = rec.handle;
        doc.block_records.add(rec).unwrap();
        let mut arc = ArcEntity::new();
        arc.center = Vector3::new(1.0, 2.0, 0.0);
        arc.radius = 5.0;
        arc.start_angle = 0.0;
        arc.end_angle = std::f64::consts::FRAC_PI_2;
        arc.common.owner_handle = owner;
        doc.add_entity(EntityType::Arc(arc)).unwrap();
        let mut ins = Insert::new("B", Vector3::new(100.0, 50.0, 0.0));
        ins.set_x_scale(-1.0);
        let pts = points(&EntityType::Insert(Box::new(ins)), Some(&doc));
        assert!(near(&pts[0], 95.0, 50.0) && near(pts.last().unwrap(), 100.0, 55.0), "{pts:?}");
    }

    #[test]
    fn test_negative_grvecs_colour_is_highlight_blue() {
        let hi = crate::rust_lisp::gr_vector_rgba_for_test(-3, 0);
        let plain = crate::rust_lisp::gr_vector_rgba_for_test(3, 0);
        assert_ne!(hi, plain);
        assert!(hi[2] > hi[0] && hi[2] > 0.9, "highlight should be blue-ish: {hi:?}");
    }

    #[test]
    fn test_timeout_stale_waiting_for_input_does_not_desync_next_step() {
        let (bridge, _cmd) = LispInteractiveBridge::new(
            "Step 1: ".to_string(),
            InteractionMode::Point,
            100,
            None,
        );
        bridge.coordinator.set_step_timeout(Duration::from_millis(50));
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            let p1 = worker.get_point(Some("Step 1: "));
            // Exceed timeout before reaching Step 2 prompt
            std::thread::sleep(Duration::from_millis(120));
            let p2 = worker.get_point(Some("Step 2: "));
            worker.finish();
            (p1, p2)
        });

        assert!(matches!(bridge.coordinator.wait_for_step(), CommandStep::NeedPoint));
        // Triggers timeout while worker sleeps 120ms -> keeps session open with NeedPoint
        let timed_out = bridge.coordinator.handle_point([1.0, 0.0, 0.0]);
        assert!(matches!(timed_out, CommandStep::NeedPoint));

        // Let worker reach Step 2 and queue its late WaitingForInput before next user click
        std::thread::sleep(Duration::from_millis(160));
        let final_step = bridge.coordinator.handle_point([2.0, 0.0, 0.0]);
        assert!(matches!(final_step, CommandStep::Done), "expected Done, got {final_step:?}");

        let (p1, p2) = handle.join().unwrap();
        assert_eq!(p1, Some([1.0, 0.0, 0.0]));
        assert_eq!(p2, Some([2.0, 0.0, 0.0]));
    }

    #[test]
    fn gr_read_accepts_text_key_options() {
        let (bridge, _cmd) = LispInteractiveBridge::new(
            String::new(),
            InteractionMode::GrRead,
            100,
            None,
        );
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            let k1 = worker.gr_read(true);
            let k2 = worker.gr_read(true);
            worker.finish();
            (k1, k2)
        });

        assert!(matches!(bridge.coordinator.wait_for_step(), CommandStep::NeedPoint));
        assert_eq!(
            bridge.coordinator.input_kind(),
            ocs_plugin_api::host::InteractiveInputKind::PointOrText { number: None }
        );
        assert!(matches!(
            bridge.coordinator.handle_text_input("M"),
            CommandStep::NeedPoint
        ));
        assert!(matches!(
            bridge.coordinator.handle_text_input("+"),
            CommandStep::Done
        ));

        let (k1, k2) = handle.join().unwrap();
        assert!(matches!(k1, Some(lisp_cad::GrReadEvent::Key(77))));
        assert!(matches!(k2, Some(lisp_cad::GrReadEvent::Key(43))));
    }

    #[test]
    fn snapshot_only_block_not_deleted_does_not_leak_or_commit_and_grread_commits_real_entities() {
        use ocs_plugin_api::host::codec::entities::{Insert, Line};
        use ocs_plugin_api::host::codec::types::Vector3;

        // Session 1: creates a snapshot-only temporary block "$TMP_LEAK", places both a real
        // LINE and an INSERT of "$TMP_LEAK" during grread, and exits WITHOUT deleting the block.
        let (bridge1, _cmd1) = LispInteractiveBridge::new(
            String::new(),
            InteractionMode::GrRead,
            100,
            None,
        );
        let worker1 = Arc::clone(&bridge1);
        let h1 = std::thread::spawn(move || {
            let _ = worker1.gr_read(true);
            worker1.coordinator.mark_snapshot_only_block("$TMP_LEAK");
            worker1.add_pending_entity(EntityType::Insert(Box::new(Insert::new(
                "$TMP_LEAK",
                Vector3::new(0.0, 0.0, 0.0),
            ))));
            worker1.add_pending_entity(EntityType::Line(Line::from_coords(
                0.0, 0.0, 0.0, 5.0, 0.0, 0.0,
            )));
            let _ = worker1.gr_read(true);
            // Ends without calling vla-Delete on "$TMP_LEAK" or removing its pending insert.
            worker1.finish();
        });

        assert!(matches!(bridge1.coordinator.wait_for_step(), CommandStep::NeedPoint));
        // On the next wait in grread, the real LINE must commit right away while the
        // snapshot-only INSERT stays held back for preview.
        match bridge1.coordinator.handle_text_input("A") {
            CommandStep::Commit(EntityType::Line(_)) => {}
            other => panic!("expected real LINE to commit on grread wait, got {other:?}"),
        }
        // When the routine finishes without deleting "$TMP_LEAK", its held-back insert must
        // be dropped (never sent to the host).
        match bridge1.coordinator.handle_text_input("B") {
            CommandStep::Done => {}
            other => panic!("expected Done without committing snapshot-only insert, got {other:?}"),
        }
        h1.join().unwrap();

        // Session 2: a later routine using the same block name "$TMP_LEAK" as a real block
        // must NOT inherit the old session's snapshot-only state.
        let (bridge2, _cmd2) = LispInteractiveBridge::new(
            String::new(),
            InteractionMode::GrRead,
            200,
            None,
        );
        assert!(
            !bridge2.coordinator.is_snapshot_only_block("$TMP_LEAK"),
            "snapshot-only block name leaked into a new interactive session"
        );
        let worker2 = Arc::clone(&bridge2);
        let h2 = std::thread::spawn(move || {
            let _ = worker2.gr_read(true);
            worker2.add_pending_entity(EntityType::Insert(Box::new(Insert::new(
                "$TMP_LEAK",
                Vector3::new(1.0, 2.0, 0.0),
            ))));
            worker2.finish();
        });

        assert!(matches!(bridge2.coordinator.wait_for_step(), CommandStep::NeedPoint));
        match bridge2.coordinator.handle_text_input("X") {
            CommandStep::CommitAndEnd(EntityType::Insert(ins)) => {
                assert_eq!(ins.block_name, "$TMP_LEAK");
            }
            other => panic!("expected real block insert to commit in session 2, got {other:?}"),
        }
        h2.join().unwrap();
    }

    #[test]
    fn entity_pick_with_text_accepts_keywords_and_object_picks() {
        let (bridge, _cmd) = LispInteractiveBridge::new(
            "Select text [New/Settings] <Exit>: ".to_string(),
            InteractionMode::EntityPickWithText,
            100,
            None,
        );
        let worker = Arc::clone(&bridge);
        let handle = std::thread::spawn(move || {
            let r1 = worker.get_entity_or_text(Some("Select text [New/Settings] <Exit>: "), true);
            let r2 = worker.get_entity_or_text(Some("Select text [New/Settings] <Exit>: "), true);
            worker.finish();
            (r1, r2)
        });

        assert!(matches!(bridge.coordinator.wait_for_step(), CommandStep::NeedPoint));
        assert!(bridge.coordinator.wants_object_pick());
        assert_eq!(
            bridge.coordinator.input_kind(),
            ocs_plugin_api::host::InteractiveInputKind::PointOrText { number: None }
        );
        assert!(matches!(
            bridge.coordinator.handle_text_input("Settings"),
            CommandStep::NeedPoint
        ));
        assert!(matches!(
            bridge.coordinator.handle_object_pick(Handle::new(42), [1.0, 2.0, 0.0]),
            CommandStep::Done
        ));

        let (r1, r2) = handle.join().unwrap();
        assert!(matches!(r1, EntityPickResult::Text(ref s) if s == "Settings"));
        assert!(matches!(r2, EntityPickResult::Picked(42, [x, y, _]) if (x - 1.0).abs() < 1e-9 && (y - 2.0).abs() < 1e-9));
    }

    #[test]
    fn text_and_mtext_emit_preview_wires_and_track_grread_modifications() {
        use ocs_plugin_api::host::codec::entities::{MText, Text};
        use ocs_plugin_api::host::codec::types::Vector3;

        let mut txt = Text::new();
        txt.value = "HELLO".to_string();
        txt.insertion_point = Vector3::new(10.0, 20.0, 0.0);
        txt.height = 2.5;
        txt.rotation = std::f64::consts::FRAC_PI_2;
        let mut wires = Vec::new();
        entity_preview_wires(&EntityType::Text(Box::new(txt.clone())), None, 0, &mut wires);
        assert_eq!(wires.len(), 1);
        match &wires[0] {
            PreviewWire::Entity(ent) => match ent.as_ref() {
                EntityType::Text(t) => {
                    assert_eq!(t.value, "HELLO");
                    assert!((t.insertion_point.x - 10.0).abs() < 1e-9);
                    assert!((t.insertion_point.y - 20.0).abs() < 1e-9);
                }
                other => panic!("expected Text entity preview, got {other:?}"),
            },
            other => panic!("expected PreviewWire::Entity, got {other:?}"),
        }

        let mut mt = MText::default();
        mt.value = "ALIGN".to_string();
        mt.insertion_point = Vector3::new(5.0, 6.0, 0.0);
        mt.height = 3.0;
        let mut m_wires = Vec::new();
        entity_preview_wires(&EntityType::MText(Box::new(mt)), None, 0, &mut m_wires);
        assert_eq!(m_wires.len(), 1);
        assert!(matches!(
            &m_wires[0],
            PreviewWire::Entity(ent) if matches!(ent.as_ref(), EntityType::MText(_))
        ));

        // Existing text modified in-place during grread should appear in gr_entity_wires
        // with its real handle preserved (so the host hides the stationary original),
        // while a newly added pending text emits Handle::NULL.
        let mut doc = CadDocument::new();
        let h = doc.add_entity(EntityType::Text(Box::new(txt.clone()))).unwrap();
        let (bridge, _cmd) = LispInteractiveBridge::new(
            String::new(),
            InteractionMode::GrRead,
            doc.next_handle(),
            Some(doc),
        );
        bridge.add_pending_entity(EntityType::Text(Box::new(txt)));
        bridge.coordinator.mark_gr_modified(h);
        bridge.coordinator.commit_gr_frame();
        let drawn = bridge.coordinator.gr_entity_wires.lock().unwrap().clone();
        assert_eq!(drawn.len(), 2, "expected pending and modified text previews");
        match (&drawn[0], &drawn[1]) {
            (PreviewWire::Entity(pending_ent), PreviewWire::Entity(mod_ent)) => {
                assert!(pending_ent.common().handle.is_null(), "pending text must use Handle::NULL");
                assert_eq!(mod_ent.common().handle, h, "modified text must keep its source handle");
            }
            other => panic!("expected two PreviewWire::Entity items, got {other:?}"),
        }
    }

    #[test]
    fn distance_to_text_and_mtext_hits_inside_oriented_box() {
        use ocs_plugin_api::host::codec::entities::{MText, Text};
        use ocs_plugin_api::host::codec::types::Vector3;

        let mut txt = Text::new();
        txt.value = "HELLO".to_string();
        txt.insertion_point = Vector3::new(10.0, 20.0, 0.0);
        txt.height = 4.0;
        let text_ent = EntityType::Text(Box::new(txt));
        // A point inside the text box hits, but a line picked there comes first.
        assert!(distance_to_entity(&text_ent, [14.0, 22.0, 0.0]) < 0.5);
        assert!(distance_to_entity(&text_ent, [14.0, 22.0, 0.0]) > 0.1);
        // Point far away is strictly positive
        assert!(distance_to_entity(&text_ent, [100.0, 100.0, 0.0]) > 50.0);

        let mut mt = MText::default();
        mt.value = "CURVE".to_string();
        mt.insertion_point = Vector3::new(0.0, 10.0, 0.0);
        mt.height = 4.0;
        let mtext_ent = EntityType::MText(Box::new(mt));
        // Default MText attachment is TopLeft (1), so body extends +X, -Y from (0, 10)
        assert!(distance_to_entity(&mtext_ent, [4.0, 8.0, 0.0]) < 0.5);
        assert!(distance_to_entity(&mtext_ent, [-50.0, -50.0, 0.0]) > 40.0);
    }
}
