//! DXF `entget` / `entmake` / `entmod` codecs for RAY, XLINE, 3DFACE, LEADER,
//! TOLERANCE, SOLID, and heavy POLYLINE (`Polyline2D` / `Polyline3D`) sequences.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{
    face3d::InvisibleEdgeFlags, Face3D, HooklineDirection, Leader, LeaderCreationType,
    LeaderPathType, Polyline2D, Polyline3D, PolylineFlags, Ray, Solid, Tolerance, Vertex2D,
    Vertex3DPolyline, VertexFlags, Viewport, XLine,
};
use ocs_plugin_api::host::codec::types::Vector3;
use ocs_plugin_api::host::{Document as CadDocument, EntityType, Handle};

pub(super) fn point(elist: &[(i16, DxfValue)], code: i16) -> Option<Vector3> {
    elist.iter().find_map(|(c, v)| match v {
        DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
        _ => None,
    })
}

pub(super) fn points(elist: &[(i16, DxfValue)], code: i16) -> Vec<Vector3> {
    elist
        .iter()
        .filter_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
            _ => None,
        })
        .collect()
}

pub(super) fn real(elist: &[(i16, DxfValue)], code: i16) -> Option<f64> {
    elist
        .iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| dxf_to_f64(v))
}

fn int(elist: &[(i16, DxfValue)], code: i16) -> Option<i64> {
    elist
        .iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| dxf_to_i64(v))
}

fn text(elist: &[(i16, DxfValue)], code: i16) -> Option<String> {
    elist.iter().find_map(|(c, v)| match v {
        DxfValue::Str(s) if *c == code => Some(s.clone()),
        _ => None,
    })
}

fn handle_group(elist: &[(i16, DxfValue)], code: i16) -> Option<Handle> {
    elist.iter().find_map(|(c, v)| {
        if *c != code {
            return None;
        }
        match v {
            DxfValue::Handle(h) => Some(Handle::new(*h)),
            DxfValue::Str(s) => u64::from_str_radix(s.trim(), 16).ok().map(Handle::new),
            DxfValue::Int(n) if *n >= 0 => Some(Handle::new(*n as u64)),
            _ => None,
        }
    })
}

fn finite_vec(v: Vector3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn normalize_dir(v: Vector3, label: &str) -> Result<Vector3, String> {
    if !finite_vec(v) {
        return Err(format!("{label} must be finite"));
    }
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len <= 1e-12 {
        return Err(format!("{label} must have non-zero length"));
    }
    Ok(Vector3::new(v.x / len, v.y / len, v.z / len))
}

fn vec_to_dxf(v: Vector3) -> DxfValue {
    DxfValue::Point([v.x, v.y, v.z])
}

// ── VIEWPORT ────────────────────────────────────────────────────────────────

/// A paper-space viewport's groups as the DXF writer puts them: 68 is 0 when
/// it is off, -1 when it is on but off screen, else its stacking order (#4895).
pub(super) fn viewport_push_groups(v: &Viewport, list: &mut Vec<(i16, DxfValue)>) {
    let flat = |p: Vector3| DxfValue::Point([p.x, p.y, 0.0]);
    let status = v.dxf_status.unwrap_or(match (v.is_on(), v.off_screen) {
        (false, _) => 0,
        (true, true) => -1,
        (true, false) => v.id,
    });
    list.push((10, vec_to_dxf(v.center)));
    list.push((40, DxfValue::Real(v.width)));
    list.push((41, DxfValue::Real(v.height)));
    list.push((68, DxfValue::Int(status.into())));
    list.push((69, DxfValue::Int(v.id.into())));
    list.push((12, flat(v.view_center)));
    list.push((13, flat(v.snap_base)));
    list.push((14, flat(v.snap_spacing)));
    list.push((15, flat(v.grid_spacing)));
    list.push((16, vec_to_dxf(v.view_direction)));
    list.push((17, vec_to_dxf(v.view_target)));
    list.push((42, DxfValue::Real(v.lens_length)));
    list.push((43, DxfValue::Real(v.front_clip_z)));
    list.push((44, DxfValue::Real(v.back_clip_z)));
    list.push((45, DxfValue::Real(v.view_height)));
    list.push((50, DxfValue::Real(v.snap_angle)));
    list.push((51, DxfValue::Real(v.twist_angle)));
    list.push((72, DxfValue::Int(v.circle_sides.into())));
    for layer in v.frozen_layers.iter().filter(|h| !h.is_null()) {
        list.push((331, DxfValue::Handle(layer.value())));
    }
    list.push((90, DxfValue::Int(v.status.to_bits().into())));
    if !v.clip_boundary_handle.is_null() {
        list.push((340, DxfValue::Handle(v.clip_boundary_handle.value())));
    }
    list.push((1, DxfValue::Str(v.style_sheet.clone())));
}

/// `entmod` of a viewport: its place and size on the sheet and the view it
/// shows. The status and ID stay the host's.
pub(super) fn viewport_apply(v: &mut Viewport, elist: &[(i16, DxfValue)]) {
    let mut changed = v.clone();
    if let Some(p) = point(elist, 10) {
        changed.center = p;
    }
    if let Some(p) = point(elist, 12) {
        changed.view_center = Vector3::new(p.x, p.y, 0.0);
    }
    if let Some(p) = point(elist, 16) {
        changed.view_direction = p;
    }
    if let Some(p) = point(elist, 17) {
        changed.view_target = p;
    }
    for (code, field) in [
        (40, &mut changed.width),
        (41, &mut changed.height),
        (42, &mut changed.lens_length),
        (45, &mut changed.view_height),
        (51, &mut changed.twist_angle),
    ] {
        if let Some(r) = real(elist, code) {
            *field = r;
        }
    }
    let sane = finite_vec(changed.center)
        && finite_vec(changed.view_center)
        && finite_vec(changed.view_target)
        && finite_vec(changed.view_direction)
        && changed.view_direction.length() > 1e-12
        && [changed.width, changed.height, changed.view_height, changed.lens_length]
            .iter()
            .all(|r| r.is_finite() && *r > 0.0)
        && changed.twist_angle.is_finite();
    if sane {
        *v = changed;
    }
}

// ── RAY ─────────────────────────────────────────────────────────────────────

pub(super) fn ray_from_elist(elist: &[(i16, DxfValue)]) -> Result<Ray, String> {
    let base = point(elist, 10).ok_or_else(|| "RAY needs a base point (group 10)".to_string())?;
    let dir = point(elist, 11)
        .ok_or_else(|| "RAY needs a direction vector (group 11)".to_string())?;
    if !finite_vec(base) {
        return Err("RAY base point must be finite".into());
    }
    let unit = normalize_dir(dir, "RAY direction")?;
    Ok(Ray::new(base, unit))
}

pub(super) fn ray_push_groups(r: &Ray, list: &mut Vec<(i16, DxfValue)>) {
    list.push((10, vec_to_dxf(r.base_point)));
    list.push((11, vec_to_dxf(r.direction)));
}

pub(super) fn ray_apply(r: &mut Ray, elist: &[(i16, DxfValue)]) {
    let mut changed = r.clone();
    if let Some(p) = point(elist, 10) {
        if !finite_vec(p) {
            return;
        }
        changed.base_point = p;
    }
    if let Some(d) = point(elist, 11) {
        let Ok(unit) = normalize_dir(d, "RAY direction") else {
            return;
        };
        changed.direction = unit;
    }
    *r = changed;
}

// ── XLINE ───────────────────────────────────────────────────────────────────

pub(super) fn xline_from_elist(elist: &[(i16, DxfValue)]) -> Result<XLine, String> {
    let base =
        point(elist, 10).ok_or_else(|| "XLINE needs a base point (group 10)".to_string())?;
    let dir = point(elist, 11)
        .ok_or_else(|| "XLINE needs a direction vector (group 11)".to_string())?;
    if !finite_vec(base) {
        return Err("XLINE base point must be finite".into());
    }
    let unit = normalize_dir(dir, "XLINE direction")?;
    Ok(XLine::new(base, unit))
}

pub(super) fn xline_push_groups(x: &XLine, list: &mut Vec<(i16, DxfValue)>) {
    list.push((10, vec_to_dxf(x.base_point)));
    list.push((11, vec_to_dxf(x.direction)));
}

pub(super) fn xline_apply(x: &mut XLine, elist: &[(i16, DxfValue)]) {
    let mut changed = x.clone();
    if let Some(p) = point(elist, 10) {
        if !finite_vec(p) {
            return;
        }
        changed.base_point = p;
    }
    if let Some(d) = point(elist, 11) {
        let Ok(unit) = normalize_dir(d, "XLINE direction") else {
            return;
        };
        changed.direction = unit;
    }
    *x = changed;
}

// ── 3DFACE ──────────────────────────────────────────────────────────────────

fn invisible_edges_from_bits(bits: i64) -> InvisibleEdgeFlags {
    let mut flags = InvisibleEdgeFlags::default();
    flags.set_first_invisible(bits & 1 != 0);
    flags.set_second_invisible(bits & 2 != 0);
    flags.set_third_invisible(bits & 4 != 0);
    flags.set_fourth_invisible(bits & 8 != 0);
    flags
}

pub(super) fn face3d_from_elist(elist: &[(i16, DxfValue)]) -> Result<Face3D, String> {
    let p1 = point(elist, 10).ok_or_else(|| "3DFACE needs first corner (group 10)".to_string())?;
    let p2 =
        point(elist, 11).ok_or_else(|| "3DFACE needs second corner (group 11)".to_string())?;
    let p3 = point(elist, 12).ok_or_else(|| "3DFACE needs third corner (group 12)".to_string())?;
    let p4 = point(elist, 13).unwrap_or(p3);
    for p in [p1, p2, p3, p4] {
        if !finite_vec(p) {
            return Err("3DFACE corners must be finite".into());
        }
    }
    let mut face = Face3D::new(p1, p2, p3, p4);
    if let Some(bits) = int(elist, 70) {
        face.invisible_edges = invisible_edges_from_bits(bits);
    }
    Ok(face)
}

pub(super) fn face3d_push_groups(f: &Face3D, list: &mut Vec<(i16, DxfValue)>) {
    list.push((10, vec_to_dxf(f.first_corner)));
    list.push((11, vec_to_dxf(f.second_corner)));
    list.push((12, vec_to_dxf(f.third_corner)));
    list.push((13, vec_to_dxf(f.fourth_corner)));
    list.push((70, DxfValue::Int(i64::from(f.invisible_edges.bits() & 0x0f))));
}

pub(super) fn face3d_apply(f: &mut Face3D, elist: &[(i16, DxfValue)]) {
    let mut changed = f.clone();
    if let Some(p) = point(elist, 10) {
        if !finite_vec(p) {
            return;
        }
        changed.first_corner = p;
    }
    if let Some(p) = point(elist, 11) {
        if !finite_vec(p) {
            return;
        }
        changed.second_corner = p;
    }
    if let Some(p) = point(elist, 12) {
        if !finite_vec(p) {
            return;
        }
        changed.third_corner = p;
    }
    if let Some(p) = point(elist, 13) {
        if !finite_vec(p) {
            return;
        }
        changed.fourth_corner = p;
    }
    if let Some(bits) = int(elist, 70) {
        changed.invisible_edges = invisible_edges_from_bits(bits);
    }
    *f = changed;
}

// ── SOLID (entmod) ──────────────────────────────────────────────────────────

pub(super) fn solid_apply(s: &mut Solid, elist: &[(i16, DxfValue)]) {
    let mut changed = s.clone();
    if let Some(p) = point(elist, 10) {
        if !finite_vec(p) {
            return;
        }
        changed.first_corner = p;
    }
    if let Some(p) = point(elist, 11) {
        if !finite_vec(p) {
            return;
        }
        changed.second_corner = p;
    }
    if let Some(p) = point(elist, 12) {
        if !finite_vec(p) {
            return;
        }
        changed.third_corner = p;
    }
    if let Some(p) = point(elist, 13) {
        if !finite_vec(p) {
            return;
        }
        changed.fourth_corner = p;
    }
    if let Some(t) = real(elist, 39) {
        if !t.is_finite() {
            return;
        }
        changed.thickness = t;
    }
    if let Some(n) = point(elist, 210) {
        let Ok(unit) = normalize_dir(n, "SOLID normal") else {
            return;
        };
        changed.normal = unit;
    }
    *s = changed;
}

// ── LEADER ──────────────────────────────────────────────────────────────────

fn leader_creation_from_code(code: i64) -> LeaderCreationType {
    match code {
        0 => LeaderCreationType::WithText,
        1 => LeaderCreationType::WithTolerance,
        2 => LeaderCreationType::WithBlock,
        _ => LeaderCreationType::NoAnnotation,
    }
}

fn leader_creation_to_code(kind: LeaderCreationType) -> i64 {
    match kind {
        LeaderCreationType::WithText => 0,
        LeaderCreationType::WithTolerance => 1,
        LeaderCreationType::WithBlock => 2,
        LeaderCreationType::NoAnnotation => 3,
    }
}

fn leader_path_from_code(code: i64) -> LeaderPathType {
    if code == 1 {
        LeaderPathType::Spline
    } else {
        LeaderPathType::StraightLine
    }
}

fn leader_path_to_code(path: LeaderPathType) -> i64 {
    match path {
        LeaderPathType::StraightLine => 0,
        LeaderPathType::Spline => 1,
    }
}

pub(super) fn leader_from_elist(
    elist: &[(i16, DxfValue)],
    default_dimstyle: &str,
) -> Result<Leader, String> {
    let verts = points(elist, 10);
    if verts.len() < 2 {
        return Err("LEADER needs at least 2 vertices (group 10)".into());
    }
    let mut l = Leader::from_vertices(verts);
    l.dimension_style = if default_dimstyle.trim().is_empty() {
        "Standard".into()
    } else {
        default_dimstyle.to_string()
    };
    l.arrow_enabled = true;
    l.path_type = LeaderPathType::StraightLine;
    l.creation_type = LeaderCreationType::NoAnnotation;
    l.hookline_enabled = false;
    l.text_height = 2.5;
    l.text_width = 0.0;
    l.normal = Vector3::new(0.0, 0.0, 1.0);
    l.horizontal_direction = Vector3::new(1.0, 0.0, 0.0);
    leader_update(&mut l, elist)?;
    Ok(l)
}

fn leader_update(l: &mut Leader, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    let verts = points(elist, 10);
    if !verts.is_empty() {
        if verts.len() < 2 {
            return Err("LEADER needs at least 2 vertices (group 10)".into());
        }
        for v in &verts {
            if !finite_vec(*v) {
                return Err("LEADER vertices must be finite".into());
            }
        }
        if verts.windows(2).all(|pair| pair[0] == pair[1]) {
            return Err("LEADER vertices must not all coincide".into());
        }
        l.vertices = verts;
    }
    if let Some(style) = text(elist, 3) {
        if style.trim().is_empty() {
            return Err("LEADER dimension style (group 3) must not be empty".into());
        }
        l.dimension_style = style;
    }
    if let Some(arrow) = int(elist, 71) {
        l.arrow_enabled = arrow != 0;
    }
    if let Some(path) = int(elist, 72) {
        l.path_type = leader_path_from_code(path);
    }
    if let Some(creation) = int(elist, 73) {
        l.creation_type = leader_creation_from_code(creation);
    }
    if let Some(hook_dir) = int(elist, 74) {
        l.hookline_direction = if hook_dir != 0 {
            HooklineDirection::Same
        } else {
            HooklineDirection::Opposite
        };
    }
    if let Some(hook) = int(elist, 75) {
        l.hookline_enabled = hook != 0;
    }
    if let Some(h) = real(elist, 40) {
        if !h.is_finite() || h <= 0.0 {
            return Err("LEADER text height (group 40) must be positive".into());
        }
        l.text_height = h;
    }
    if let Some(w) = real(elist, 41) {
        if !w.is_finite() || w < 0.0 {
            return Err("LEADER text width (group 41) must be non-negative".into());
        }
        l.text_width = w;
    }
    if let Some(n) = point(elist, 210) {
        l.normal = normalize_dir(n, "LEADER normal")?;
    }
    if let Some(hd) = point(elist, 211) {
        l.horizontal_direction = normalize_dir(hd, "LEADER horizontal direction")?;
    }
    if let Some(bo) = point(elist, 212) {
        if !finite_vec(bo) {
            return Err("LEADER block offset must be finite".into());
        }
        l.block_offset = bo;
    }
    if let Some(ao) = point(elist, 213) {
        if !finite_vec(ao) {
            return Err("LEADER annotation offset must be finite".into());
        }
        l.annotation_offset = ao;
    }
    if let Some(ah) = handle_group(elist, 340) {
        l.annotation_handle = ah;
        if !ah.is_null() && l.creation_type == LeaderCreationType::NoAnnotation {
            l.creation_type = LeaderCreationType::WithText;
        }
    }
    if l.creation_type == LeaderCreationType::NoAnnotation {
        l.annotation_handle = Handle::NULL;
    }
    Ok(())
}

pub(super) fn leader_push_groups(l: &Leader, list: &mut Vec<(i16, DxfValue)>) {
    list.push((3, DxfValue::Str(l.dimension_style.clone())));
    list.push((71, DxfValue::Int(i64::from(l.arrow_enabled))));
    list.push((72, DxfValue::Int(leader_path_to_code(l.path_type))));
    list.push((73, DxfValue::Int(leader_creation_to_code(l.creation_type))));
    list.push((
        74,
        DxfValue::Int(match l.hookline_direction {
            HooklineDirection::Same => 1,
            HooklineDirection::Opposite => 0,
        }),
    ));
    list.push((75, DxfValue::Int(i64::from(l.hookline_enabled))));
    list.push((40, DxfValue::Real(l.text_height)));
    list.push((41, DxfValue::Real(l.text_width)));
    list.push((76, DxfValue::Int(l.vertices.len() as i64)));
    for v in &l.vertices {
        list.push((10, vec_to_dxf(*v)));
    }
    if !l.annotation_handle.is_null() {
        list.push((340, DxfValue::Handle(l.annotation_handle.value())));
    }
    list.push((210, vec_to_dxf(l.normal)));
    list.push((211, vec_to_dxf(l.horizontal_direction)));
    list.push((212, vec_to_dxf(l.block_offset)));
    list.push((213, vec_to_dxf(l.annotation_offset)));
}

pub(super) fn leader_apply(l: &mut Leader, elist: &[(i16, DxfValue)]) {
    let mut changed = l.clone();
    if leader_update(&mut changed, elist).is_ok() {
        *l = changed;
    }
}

// ── TOLERANCE (Feature Control Frame) ───────────────────────────────────────

pub(super) fn tolerance_from_elist(
    elist: &[(i16, DxfValue)],
    default_dimstyle: &str,
) -> Result<Tolerance, String> {
    let ins = point(elist, 10)
        .ok_or_else(|| "TOLERANCE needs an insertion point (group 10)".to_string())?;
    let txt = text(elist, 1)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "TOLERANCE needs non-empty text (group 1)".to_string())?;
    if !finite_vec(ins) {
        return Err("TOLERANCE insertion point must be finite".into());
    }
    let mut tol = Tolerance::with_text(ins, txt);
    if !default_dimstyle.trim().is_empty() {
        tol.dimension_style_name = default_dimstyle.to_string();
    }
    tolerance_update(&mut tol, elist)?;
    Ok(tol)
}

fn tolerance_update(tol: &mut Tolerance, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    if let Some(ins) = point(elist, 10) {
        if !finite_vec(ins) {
            return Err("TOLERANCE insertion point must be finite".into());
        }
        tol.insertion_point = ins;
    }
    if let Some(txt) = text(elist, 1) {
        if txt.trim().is_empty() {
            return Err("TOLERANCE text (group 1) must not be empty".into());
        }
        tol.text = txt;
    }
    if let Some(style) = text(elist, 3) {
        if style.trim().is_empty() {
            return Err("TOLERANCE dimension style (group 3) must not be empty".into());
        }
        tol.dimension_style_name = style;
    }
    if let Some(dir) = point(elist, 11) {
        tol.direction = normalize_dir(dir, "TOLERANCE direction")?;
    }
    if let Some(n) = point(elist, 210) {
        tol.normal = normalize_dir(n, "TOLERANCE normal")?;
    }
    Ok(())
}

pub(super) fn tolerance_push_groups(tol: &Tolerance, list: &mut Vec<(i16, DxfValue)>) {
    list.push((3, DxfValue::Str(tol.dimension_style_name.clone())));
    list.push((10, vec_to_dxf(tol.insertion_point)));
    list.push((1, DxfValue::Str(tol.text.clone())));
    list.push((210, vec_to_dxf(tol.normal)));
    list.push((11, vec_to_dxf(tol.direction)));
}

pub(super) fn tolerance_apply(tol: &mut Tolerance, elist: &[(i16, DxfValue)]) {
    let mut changed = tol.clone();
    if tolerance_update(&mut changed, elist).is_ok() {
        *tol = changed;
    }
}

// ── POLYLINE (Polyline2D & Polyline3D) + VERTEX + SEQEND ───────────────────

/// Dedicated handle ranges for synthetic VERTEX and SEQEND children of heavy
/// polylines, disjoint from `ATTRIB_HANDLE_PREFIX` (0x01) and `is_synthetic_vla_handle` (0xF0..=0xFF).
/// All ranges are listed in `lisp_cad::handle_space`.
pub(super) const POLY_VERTEX_HANDLE_PREFIX: u64 = lisp_cad::handle_space::POLY_VERTEX;
pub(super) const POLY_SEQEND_HANDLE_PREFIX: u64 = lisp_cad::handle_space::POLY_SEQEND;
const PREFIX_MASK: u64 = lisp_cad::handle_space::PREFIX_MASK;

pub(super) fn poly_vertex_handle(poly: u64, index: usize) -> u64 {
    POLY_VERTEX_HANDLE_PREFIX | ((poly & 0x0000_00FF_FFFF_FFFF) << 16) | (index as u64 & 0xFFFF)
}

pub(super) fn poly_seqend_handle(poly: u64) -> u64 {
    POLY_SEQEND_HANDLE_PREFIX | (poly & 0x00FF_FFFF_FFFF_FFFF)
}

pub(super) enum PolylineChild {
    Vertex(usize),
    Seqend,
}

/// A heavy POLYLINE being built by an `entmake` sequence: POLYLINE, VERTEX..., SEQEND.
pub(super) enum PendingPolyline {
    Poly2D(Polyline2D),
    Poly3D(Polyline3D),
}

impl PendingPolyline {
    pub(super) fn start(
        elist: &[(i16, DxfValue)],
        default_layer: &str,
        default_color: Option<ocs_plugin_api::host::codec::types::Color>,
    ) -> Result<Self, String> {
        let flags_bits = int(elist, 70).unwrap_or(0);
        if (flags_bits & (16 | 64)) != 0 {
            return Err("entmake POLYLINE: polygon/polyface mesh flags (16, 64) are not supported".into());
        }
        let is_3d = (flags_bits & 8) != 0;
        let layer = text(elist, 8).unwrap_or_else(|| default_layer.to_string());
        let color = int(elist, 62)
            .map(|c| {
                if c == 256 {
                    ocs_plugin_api::host::codec::types::Color::ByLayer
                } else if c == 0 {
                    ocs_plugin_api::host::codec::types::Color::ByBlock
                } else {
                    ocs_plugin_api::host::codec::types::Color::from_index(c.abs() as i16)
                }
            })
            .or(default_color);
        let elev = point(elist, 10)
            .map(|p| p.z)
            .or_else(|| real(elist, 38))
            .unwrap_or(0.0);
        if !elev.is_finite() {
            return Err("POLYLINE elevation must be finite".into());
        }
        let normal = match point(elist, 210) {
            Some(n) => normalize_dir(n, "POLYLINE normal")?,
            None => Vector3::new(0.0, 0.0, 1.0),
        };
        let sw = real(elist, 40).unwrap_or(0.0);
        let ew = real(elist, 41).unwrap_or(0.0);
        if !sw.is_finite() || !ew.is_finite() {
            return Err("POLYLINE widths must be finite".into());
        }

        if is_3d {
            let mut pl = Polyline3D::new();
            pl.common.layer = layer;
            if let Some(col) = color {
                pl.common.color = col;
            }
            pl.flags.closed = (flags_bits & 1) != 0;
            pl.flags.spline_fit = (flags_bits & 4) != 0;
            pl.elevation = elev;
            pl.default_start_width = sw;
            pl.default_end_width = ew;
            pl.normal = normal;
            let mut ent = EntityType::Polyline3D(Box::new(pl));
            super::apply_header_groups(&mut ent, elist);
            let EntityType::Polyline3D(pl) = ent else {
                unreachable!()
            };
            Ok(Self::Poly3D(*pl))
        } else {
            let mut pl = Polyline2D::new();
            pl.common.layer = layer;
            if let Some(col) = color {
                pl.common.color = col;
            }
            pl.flags = PolylineFlags::from_bits(flags_bits as u16);
            pl.elevation = elev;
            pl.start_width = sw;
            pl.end_width = ew;
            if let Some(t) = real(elist, 39) {
                if !t.is_finite() {
                    return Err("POLYLINE thickness must be finite".into());
                }
                pl.thickness = t;
            }
            pl.normal = normal;
            let mut ent = EntityType::Polyline2D(Box::new(pl));
            super::apply_header_groups(&mut ent, elist);
            let EntityType::Polyline2D(pl) = ent else {
                unreachable!()
            };
            Ok(Self::Poly2D(*pl))
        }
    }

    pub(super) fn push_vertex(&mut self, elist: &[(i16, DxfValue)]) -> Result<(), String> {
        let pt =
            point(elist, 10).ok_or_else(|| "VERTEX needs a location (group 10)".to_string())?;
        if !finite_vec(pt) {
            return Err("VERTEX location must be finite".into());
        }
        match self {
            Self::Poly2D(pl) => {
                let mut v = Vertex2D::new(pt);
                if let Some(sw) = real(elist, 40) {
                    if !sw.is_finite() {
                        return Err("VERTEX start width must be finite".into());
                    }
                    v.start_width = sw;
                }
                if let Some(ew) = real(elist, 41) {
                    if !ew.is_finite() {
                        return Err("VERTEX end width must be finite".into());
                    }
                    v.end_width = ew;
                }
                if let Some(b) = real(elist, 42) {
                    if !b.is_finite() {
                        return Err("VERTEX bulge must be finite".into());
                    }
                    v.bulge = b;
                }
                if let Some(f) = int(elist, 70) {
                    v.flags = VertexFlags::from_bits(f as u8);
                }
                pl.vertices.push(v);
            }
            Self::Poly3D(pl) => {
                let mut v = Vertex3DPolyline::new(pt);
                if let Some(f) = int(elist, 70) {
                    v.flags = f as i32;
                }
                pl.vertices.push(v);
            }
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<EntityType, String> {
        match self {
            Self::Poly2D(pl) => {
                if pl.vertices.len() < 2 {
                    return Err("POLYLINE needs at least 2 VERTEX entities before SEQEND".into());
                }
                Ok(EntityType::Polyline2D(Box::new(pl)))
            }
            Self::Poly3D(pl) => {
                if pl.vertices.len() < 2 {
                    return Err("3D POLYLINE needs at least 2 VERTEX entities before SEQEND".into());
                }
                Ok(EntityType::Polyline3D(Box::new(pl)))
            }
        }
    }
}

pub(super) fn poly2d_push_groups(p: &Polyline2D, list: &mut Vec<(i16, DxfValue)>) {
    list.push((66, DxfValue::Int(1)));
    list.push((10, DxfValue::Point([0.0, 0.0, p.elevation])));
    if p.thickness.abs() > 1e-12 {
        list.push((39, DxfValue::Real(p.thickness)));
    }
    list.push((70, DxfValue::Int(i64::from(p.flags.bits()))));
    list.push((40, DxfValue::Real(p.start_width)));
    list.push((41, DxfValue::Real(p.end_width)));
    list.push((210, vec_to_dxf(p.normal)));
}

pub(super) fn poly3d_push_groups(p: &Polyline3D, list: &mut Vec<(i16, DxfValue)>) {
    let mut flags: i64 = 8; // 3D polyline bit
    if p.flags.closed {
        flags |= 1;
    }
    if p.flags.spline_fit {
        flags |= 4;
    }
    list.push((66, DxfValue::Int(1)));
    list.push((10, DxfValue::Point([0.0, 0.0, p.elevation])));
    list.push((70, DxfValue::Int(flags)));
    list.push((40, DxfValue::Real(p.default_start_width)));
    list.push((41, DxfValue::Real(p.default_end_width)));
    list.push((210, vec_to_dxf(p.normal)));
}

pub(super) fn poly2d_apply(p: &mut Polyline2D, elist: &[(i16, DxfValue)]) {
    let mut changed = p.clone();
    if let Some(bits) = int(elist, 70) {
        changed.flags = PolylineFlags::from_bits(bits as u16);
    }
    if let Some(pt) = point(elist, 10) {
        if !pt.z.is_finite() {
            return;
        }
        changed.elevation = pt.z;
    }
    if let Some(elev) = real(elist, 38) {
        if !elev.is_finite() {
            return;
        }
        changed.elevation = elev;
    }
    if let Some(t) = real(elist, 39) {
        if !t.is_finite() {
            return;
        }
        changed.thickness = t;
    }
    if let Some(sw) = real(elist, 40) {
        if !sw.is_finite() {
            return;
        }
        changed.start_width = sw;
    }
    if let Some(ew) = real(elist, 41) {
        if !ew.is_finite() {
            return;
        }
        changed.end_width = ew;
    }
    if let Some(n) = point(elist, 210) {
        let Ok(unit) = normalize_dir(n, "POLYLINE normal") else {
            return;
        };
        changed.normal = unit;
    }
    *p = changed;
}

pub(super) fn poly3d_apply(p: &mut Polyline3D, elist: &[(i16, DxfValue)]) {
    let mut changed = p.clone();
    if let Some(bits) = int(elist, 70) {
        changed.flags.closed = (bits & 1) != 0;
        changed.flags.spline_fit = (bits & 4) != 0;
    }
    if let Some(pt) = point(elist, 10) {
        if !pt.z.is_finite() {
            return;
        }
        changed.elevation = pt.z;
    }
    if let Some(elev) = real(elist, 38) {
        if !elev.is_finite() {
            return;
        }
        changed.elevation = elev;
    }
    if let Some(sw) = real(elist, 40) {
        if !sw.is_finite() {
            return;
        }
        changed.default_start_width = sw;
    }
    if let Some(ew) = real(elist, 41) {
        if !ew.is_finite() {
            return;
        }
        changed.default_end_width = ew;
    }
    if let Some(n) = point(elist, 210) {
        let Ok(unit) = normalize_dir(n, "POLYLINE normal") else {
            return;
        };
        changed.normal = unit;
    }
    *p = changed;
}

pub(super) fn poly_vertex_apply(ent: &mut EntityType, vertex_idx: usize, elist: &[(i16, DxfValue)]) {
    match ent {
        EntityType::Polyline2D(pl) => {
            let Some(v) = pl.vertices.get_mut(vertex_idx) else {
                return;
            };
            let mut changed = v.clone();
            if let Some(pt) = point(elist, 10) {
                if !finite_vec(pt) {
                    return;
                }
                changed.location = pt;
            }
            if let Some(sw) = real(elist, 40) {
                if !sw.is_finite() {
                    return;
                }
                changed.start_width = sw;
            }
            if let Some(ew) = real(elist, 41) {
                if !ew.is_finite() {
                    return;
                }
                changed.end_width = ew;
            }
            if let Some(b) = real(elist, 42) {
                if !b.is_finite() {
                    return;
                }
                changed.bulge = b;
            }
            if let Some(f) = int(elist, 70) {
                changed.flags = VertexFlags::from_bits(f as u8);
            }
            *v = changed;
        }
        EntityType::Polyline3D(pl) => {
            let Some(v) = pl.vertices.get_mut(vertex_idx) else {
                return;
            };
            let mut changed = v.clone();
            if let Some(pt) = point(elist, 10) {
                if !finite_vec(pt) {
                    return;
                }
                changed.position = pt;
            }
            if let Some(f) = int(elist, 70) {
                changed.flags = f as i32;
            }
            *v = changed;
        }
        _ => {}
    }
}

/// Decode a synthetic VERTEX or SEQEND handle back to `(owner_polyline_handle, child)`.
pub(super) fn decode_polyline_child(handle: u64) -> Option<(Handle, PolylineChild)> {
    match handle & PREFIX_MASK {
        POLY_VERTEX_HANDLE_PREFIX => {
            let payload = handle & !PREFIX_MASK;
            let owner = payload >> 16;
            let idx = (payload & 0xFFFF) as usize;
            if owner == 0 {
                return None;
            }
            Some((Handle::new(owner), PolylineChild::Vertex(idx)))
        }
        POLY_SEQEND_HANDLE_PREFIX => {
            let owner = handle & !PREFIX_MASK;
            if owner == 0 {
                return None;
            }
            Some((Handle::new(owner), PolylineChild::Seqend))
        }
        _ => None,
    }
}

/// Build DXF groups for a decoded synthetic VERTEX or SEQEND from its owner entity.
pub(super) fn polyline_child_from_entity(
    owner_handle: Handle,
    ent: &EntityType,
    child: PolylineChild,
    handle: u64,
) -> Option<Vec<(i16, DxfValue)>> {
    let layer = ent.common().layer.clone();
    match (ent, child) {
        (EntityType::Polyline2D(pl), PolylineChild::Vertex(i)) => {
            let v = pl.vertices.get(i)?;
            Some(vec![
                (-1, DxfValue::Handle(handle)),
                (0, DxfValue::Str("VERTEX".into())),
                (330, DxfValue::Handle(owner_handle.value())),
                (5, DxfValue::Handle(handle)),
                (100, DxfValue::Str("AcDbEntity".into())),
                (8, DxfValue::Str(layer)),
                (100, DxfValue::Str("AcDbVertex".into())),
                (100, DxfValue::Str("AcDb2dVertex".into())),
                (10, vec_to_dxf(v.location)),
                (40, DxfValue::Real(v.start_width)),
                (41, DxfValue::Real(v.end_width)),
                (42, DxfValue::Real(v.bulge)),
                (70, DxfValue::Int(i64::from(v.flags.bits()))),
            ])
        }
        (EntityType::Polyline3D(pl), PolylineChild::Vertex(i)) => {
            let v = pl.vertices.get(i)?;
            Some(vec![
                (-1, DxfValue::Handle(handle)),
                (0, DxfValue::Str("VERTEX".into())),
                (330, DxfValue::Handle(owner_handle.value())),
                (5, DxfValue::Handle(handle)),
                (100, DxfValue::Str("AcDbEntity".into())),
                (8, DxfValue::Str(layer)),
                (100, DxfValue::Str("AcDbVertex".into())),
                (100, DxfValue::Str("AcDb3dPolylineVertex".into())),
                (10, vec_to_dxf(v.position)),
                (70, DxfValue::Int(i64::from(v.flags | 32))),
            ])
        }
        (EntityType::Polyline2D(_) | EntityType::Polyline3D(_), PolylineChild::Seqend) => {
            Some(vec![
                (-1, DxfValue::Handle(handle)),
                (0, DxfValue::Str("SEQEND".into())),
                (330, DxfValue::Handle(owner_handle.value())),
                (5, DxfValue::Handle(handle)),
                (100, DxfValue::Str("AcDbEntity".into())),
                (8, DxfValue::Str(layer)),
            ])
        }
        _ => None,
    }
}

/// `entget` for a synthetic VERTEX or SEQEND belonging to a `Polyline2D` / `Polyline3D`.
pub(super) fn polyline_child_to_dxf(doc: &CadDocument, handle: u64) -> Option<Vec<(i16, DxfValue)>> {
    let (owner_handle, child) = decode_polyline_child(handle)?;
    let ent = doc.get_entity(owner_handle)?;
    polyline_child_from_entity(owner_handle, ent, child, handle)
}

/// Append a heavy polyline's synthetic VERTEX and SEQEND handles to `entnext` output.
pub(super) fn push_polyline_children(ent: &EntityType, hv: u64, out: &mut Vec<u64>) {
    let count = match ent {
        EntityType::Polyline2D(p) => p.vertices.len(),
        EntityType::Polyline3D(p) => p.vertices.len(),
        _ => return,
    };
    for i in 0..count {
        out.push(poly_vertex_handle(hv, i));
    }
    out.push(poly_seqend_handle(hv));
}

#[cfg(test)]
mod tests {
    use ocs_plugin_api::entity_coverage::{
        validate_canvas_entity_references, validate_new_canvas_entity,
    };
    use ocs_plugin_api::host::{EntityType, HostApi};

    const HELPERS: &str = r#"
      (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
      (defun try-make (l / r)
        (setq r (vl-catch-all-apply 'entmake (list l)))
        (if (and r (not (vl-catch-all-error-p r))) "made" "refused"))
    "#;

    fn run_with_host(code: &str) -> (String, crate::context::DebugHost) {
        let mut host = crate::context::DebugHost::new(None);
        let full = format!("{HELPERS}{code}");
        let ok = super::super::eval_lisp_expr(&full, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        (out, host)
    }

    fn assert_all_host_valid(host: &crate::context::DebugHost) {
        let doc = host.document();
        for ent in doc.entities() {
            if matches!(ent, EntityType::Block(_) | EntityType::BlockEnd(_)) {
                continue;
            }
            validate_new_canvas_entity(ent)
                .unwrap_or_else(|e| panic!("validate_new_canvas_entity failed for {ent:?}: {e}"));
            validate_canvas_entity_references(doc, ent)
                .unwrap_or_else(|e| panic!("validate_canvas_entity_references failed for {ent:?}: {e}"));
        }
    }

    #[test]
    fn ray_and_xline_entmake_entget_entmod() {
        let (out, host) = run_with_host(
            r#"
            (setq r (entmakex '((0 . "RAY") (8 . "GUIDE") (10 1.0 2.0 0.0) (11 3.0 4.0 0.0))))
            (setq rg (entget r))
            (show "R0" (list (cdr (assoc 0 rg)) (cdr (assoc 8 rg)) (cdr (assoc 10 rg)) (cdr (assoc 11 rg))))
            (show "ROBJ" (vla-get-ObjectName (vlax-ename->vla-object r)))
            (entmod (subst '(11 0.0 5.0 0.0) (assoc 11 rg) (subst '(10 10.0 20.0 0.0) (assoc 10 rg) rg)))
            (setq rg2 (entget r))
            (show "RMOD" (list (cdr (assoc 10 rg2)) (cdr (assoc 11 rg2))))

            (setq x (entmakex '((0 . "XLINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
            (setq xg (entget x))
            (show "X0" (list (cdr (assoc 0 xg)) (cdr (assoc 10 xg)) (cdr (assoc 11 xg))))
            (show "XOBJ" (vla-get-ObjectName (vlax-ename->vla-object x)))
            (entmod (subst '(11 0.0 1.0 0.0) (assoc 11 xg) xg))
            (show "XMOD" (cdr (assoc 11 (entget x))))

            (show "BAD" (list
              (try-make '((0 . "RAY") (10 0.0 0.0 0.0) (11 0.0 0.0 0.0)))
              (try-make '((0 . "RAY") (10 0.0 0.0 0.0)))
              (try-make '((0 . "XLINE") (10 0.0 0.0 0.0) (11 0.0 0.0 0.0)))))
            "#,
        );
        assert!(out.contains(r#"R0=("RAY" "GUIDE" (1.0 2.0 0.0) (0.6 0.8 0.0))"#), "{out}");
        assert!(out.contains(r#"ROBJ="AcDbRay""#), "{out}");
        assert!(out.contains(r#"RMOD=((10.0 20.0 0.0) (0.0 1.0 0.0))"#), "{out}");
        assert!(out.contains(r#"X0=("XLINE" (0.0 0.0 0.0) (1.0 0.0 0.0))"#), "{out}");
        assert!(out.contains(r#"XOBJ="AcDbXline""#), "{out}");
        assert!(out.contains(r#"XMOD=(0.0 1.0 0.0)"#), "{out}");
        assert!(out.contains(r#"BAD=("refused" "refused" "refused")"#), "{out}");
        assert_all_host_valid(&host);
    }

    #[test]
    fn face3d_solid_and_point_entmake_entget_entmod() {
        let (out, host) = run_with_host(
            r#"
            ;; 3DFACE (4 corners + invisible edge bits)
            (setq f4 (entmakex '((0 . "3DFACE") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (12 10.0 10.0 5.0) (13 0.0 10.0 5.0) (70 . 5))))
            (setq fg (entget f4))
            (show "F4" (list (cdr (assoc 0 fg)) (cdr (assoc 12 fg)) (cdr (assoc 13 fg)) (cdr (assoc 70 fg))))
            (entmod (subst '(70 . 10) (assoc 70 fg) (subst '(13 0.0 12.0 6.0) (assoc 13 fg) fg)))
            (setq fg2 (entget f4))
            (show "F4MOD" (list (cdr (assoc 13 fg2)) (cdr (assoc 70 fg2))))

            ;; 3-sided 3DFACE (13 omitted -> equals 12)
            (setq f3 (entmakex '((0 . "3DFACE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0) (12 2.5 5.0 3.0))))
            (show "F3" (cdr (assoc 13 (entget f3))))
            (show "FBAD" (try-make '((0 . "3DFACE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))

            ;; SOLID entmod
            (setq s (entmakex '((0 . "SOLID") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (12 0.0 10.0 0.0) (13 10.0 10.0 0.0))))
            (setq sg (entget s))
            (entmod (subst '(13 20.0 20.0 0.0) (assoc 13 sg) sg))
            (show "SMOD" (cdr (assoc 13 (entget s))))

            ;; POINT with angle (50) and entmod
            (setq pt (entmakex '((0 . "POINT") (10 3.0 4.0 0.0) (50 . 1.5))))
            (setq pg (entget pt))
            (show "PT0" (list (cdr (assoc 10 pg)) (cdr (assoc 50 pg))))
            (entmod (subst '(50 . 0.5) (assoc 50 pg) (subst '(10 7.0 8.0 1.0) (assoc 10 pg) pg)))
            (setq pg2 (entget pt))
            (show "PTMOD" (list (cdr (assoc 10 pg2)) (cdr (assoc 50 pg2))))
            "#,
        );
        assert!(out.contains(r#"F4=("3DFACE" (10.0 10.0 5.0) (0.0 10.0 5.0) 5)"#), "{out}");
        assert!(out.contains(r#"F4MOD=((0.0 12.0 6.0) 10)"#), "{out}");
        assert!(out.contains(r#"F3=(2.5 5.0 3.0)"#), "{out}");
        assert!(out.contains(r#"FBAD="refused""#), "{out}");
        assert!(out.contains(r#"SMOD=(20.0 20.0 0.0)"#), "{out}");
        assert!(out.contains(r#"PT0=((3.0 4.0 0.0) 1.5)"#), "{out}");
        assert!(out.contains(r#"PTMOD=((7.0 8.0 1.0) 0.5)"#), "{out}");
        assert_all_host_valid(&host);
    }

    #[test]
    fn leader_mleader_and_tolerance_entmake_entget_entmod() {
        let (out, host) = run_with_host(
            r#"
            ;; LEADER
            (setq ld (entmakex '((0 . "LEADER") (3 . "Standard") (71 . 1) (72 . 1) (40 . 3.0) (10 0.0 0.0 0.0) (10 5.0 5.0 0.0) (10 10.0 5.0 0.0))))
            (setq lg (entget ld))
            (show "LD0" (list (cdr (assoc 0 lg)) (cdr (assoc 71 lg)) (cdr (assoc 72 lg)) (cdr (assoc 76 lg)) (cdr (assoc 40 lg))))
            (entmod (subst '(71 . 0) (assoc 71 lg) (subst '(72 . 0) (assoc 72 lg) lg)))
            (setq lg2 (entget ld))
            (show "LDMOD" (list (cdr (assoc 71 lg2)) (cdr (assoc 72 lg2))))
            (show "LDBAD" (list
              (try-make '((0 . "LEADER") (10 0.0 0.0 0.0)))
              (try-make '((0 . "LEADER") (10 1.0 1.0 0.0) (10 1.0 1.0 0.0)))))

            ;; MULTILEADER
            (setq ml (entmakex '((0 . "MULTILEADER") (10 0.0 0.0 0.0) (10 10.0 10.0 0.0) (304 . "Callout A") (40 . 3.5))))
            (setq mg (entget ml))
            (show "ML0" (list (cdr (assoc 0 mg)) (cdr (assoc 172 mg)) (cdr (assoc 304 mg))))
            (entmod (subst '(304 . "Callout B") (assoc 304 mg) mg))
            (show "MLMOD" (cdr (assoc 304 (entget ml))))
            (show "MLBAD" (try-make '((0 . "MULTILEADER") (10 0.0 0.0 0.0) (304 . "x"))))

            ;; TOLERANCE
            (setq tl (entmakex '((0 . "TOLERANCE") (10 5.0 6.0 0.0) (1 . "{\\Fgdt;j}%%v0.05%%vA") (11 3.0 4.0 0.0))))
            (setq tg (entget tl))
            (show "TL0" (list (cdr (assoc 0 tg)) (cdr (assoc 10 tg)) (cdr (assoc 11 tg)) (cdr (assoc 1 tg))))
            (show "TLOBJ" (vla-get-ObjectName (vlax-ename->vla-object tl)))
            (entmod (subst '(1 . "{\\Fgdt;p}%%v0.1") (assoc 1 tg) (subst '(10 8.0 9.0 0.0) (assoc 10 tg) tg)))
            (setq tg2 (entget tl))
            (show "TLMOD" (list (cdr (assoc 10 tg2)) (cdr (assoc 1 tg2))))
            (show "TLBAD" (try-make '((0 . "TOLERANCE") (10 0.0 0.0 0.0) (1 . ""))))
            "#,
        );
        assert!(out.contains(r#"LD0=("LEADER" 1 1 3 3.0)"#), "{out}");
        assert!(out.contains(r#"LDMOD=(0 0)"#), "{out}");
        assert!(out.contains(r#"LDBAD=("refused" "refused")"#), "{out}");
        assert!(out.contains(r#"ML0=("MULTILEADER" 2 "Callout A")"#), "{out}");
        assert!(out.contains(r#"MLMOD="Callout B""#), "{out}");
        assert!(out.contains(r#"MLBAD="refused""#), "{out}");
        assert!(out.contains(r#"TL0=("TOLERANCE" (5.0 6.0 0.0) (0.6 0.8 0.0) "{\\Fgdt;j}%%v0.05%%vA")"#), "{out}");
        assert!(out.contains(r#"TLOBJ="AcDbFcf""#), "{out}");
        assert!(out.contains(r#"TLMOD=((8.0 9.0 0.0) "{\\Fgdt;p}%%v0.1")"#), "{out}");
        assert!(out.contains(r#"TLBAD="refused""#), "{out}");
        assert_all_host_valid(&host);
    }

    #[test]
    fn heavy_polyline_2d_and_3d_sequence_entmake_entnext_entget_entmod() {
        let (out, host) = run_with_host(
            r#"
            ;; 2D heavy POLYLINE -> VERTEX -> SEQEND
            (entmake '((0 . "POLYLINE") (66 . 1) (70 . 0) (10 0.0 0.0 2.0) (40 . 0.5) (41 . 0.5)))
            (entmake '((0 . "VERTEX") (10 0.0 0.0 2.0) (42 . 0.25)))
            (entmake '((0 . "VERTEX") (10 10.0 0.0 2.0)))
            (entmake '((0 . "VERTEX") (10 10.0 10.0 2.0)))
            (entmake '((0 . "SEQEND")))
            (setq p2 (entlast))
            (setq p2g (entget p2))
            (show "P2" (list (cdr (assoc 0 p2g)) (cdr (assoc 66 p2g)) (cdr (assoc 70 p2g)) (cdr (assoc 10 p2g))))

            ;; Walk vertices and SEQEND with entnext
            (setq v1 (entnext p2) v2 (entnext v1) v3 (entnext v2) sq (entnext v3))
            (show "WALK2" (list
              (cdr (assoc 0 (entget v1))) (cdr (assoc 42 (entget v1)))
              (cdr (assoc 10 (entget v2)))
              (cdr (assoc 0 (entget sq)))))

            ;; entmod header (close it) and a vertex (move + change bulge)
            (entmod (subst '(70 . 1) (assoc 70 p2g) p2g))
            (setq v2g (entget v2))
            (entmod (subst '(42 . 1.0) (assoc 42 v2g) (subst '(10 12.0 1.0 2.0) (assoc 10 v2g) v2g)))
            (show "P2MOD" (list (cdr (assoc 70 (entget p2))) (cdr (assoc 10 (entget v2))) (cdr (assoc 42 (entget v2)))))

            ;; 3D heavy POLYLINE (70 . 8) -> VERTEX -> SEQEND
            (entmake '((0 . "POLYLINE") (66 . 1) (70 . 8)))
            (entmake '((0 . "VERTEX") (10 0.0 0.0 0.0)))
            (entmake '((0 . "VERTEX") (10 5.0 0.0 3.0)))
            (entmake '((0 . "VERTEX") (10 5.0 5.0 7.0)))
            (entmake '((0 . "SEQEND")))
            (setq p3 (entlast))
            (setq p3g (entget p3))
            (setq w1 (entnext p3) w2 (entnext w1) w3 (entnext w2) sq3 (entnext w3))
            (show "P3" (list (cdr (assoc 0 p3g)) (cdr (assoc 70 p3g)) (cdr (assoc 10 (entget w3))) (cdr (assoc 0 (entget sq3)))))
            (setq w2g (entget w2))
            (entmod (subst '(10 6.0 1.0 9.0) (assoc 10 w2g) w2g))
            (show "P3MOD" (cdr (assoc 10 (entget w2))))

            ;; Refusals: VERTEX outside POLYLINE, SEQEND with < 2 vertices
            (show "PBAD1" (try-make '((0 . "VERTEX") (10 0.0 0.0 0.0))))
            (entmake '((0 . "POLYLINE") (66 . 1) (70 . 8)))
            (entmake '((0 . "VERTEX") (10 0.0 0.0 0.0)))
            (show "PBAD2" (try-make '((0 . "SEQEND"))))
            "#,
        );
        assert!(out.contains(r#"P2=("POLYLINE" 1 0 (0.0 0.0 2.0))"#), "{out}");
        assert!(out.contains(r#"WALK2=("VERTEX" 0.25 (10.0 0.0 2.0) "SEQEND")"#), "{out}");
        assert!(out.contains(r#"P2MOD=(1 (12.0 1.0 2.0) 1.0)"#), "{out}");
        assert!(out.contains(r#"P3=("POLYLINE" 8 (5.0 5.0 7.0) "SEQEND")"#), "{out}");
        assert!(out.contains(r#"P3MOD=(6.0 1.0 9.0)"#), "{out}");
        assert!(out.contains(r#"PBAD1="refused""#), "{out}");
        assert!(out.contains(r#"PBAD2="refused""#), "{out}");
        assert_all_host_valid(&host);
    }

    /// What belongs to an object goes with it: the vertices of a heavy polyline
    /// and the attributes of a block, in a copy and in place.
    #[test]
    fn activex_moves_and_copies_an_object_with_its_parts() {
        let (out, host) = run_with_host(
            r#"
            (setq ms (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))))
            (setq flat (vla-AddPolyline ms '(0.0 0.0 5.0 10.0 0.0 5.0 10.0 10.0 5.0)))
            (setq p (vla-Add3DPoly ms '(0.0 0.0 0.0 10.0 0.0 0.0 10.0 10.0 4.0)))
            (vla-Move p '(0.0 0.0 0.0) '(1.0 2.0 3.0))
            (show "MOVED" (vlax-curve-getEndPoint p))
            (show "MADE" (length (vlax-safearray->list (vla-ArrayRectangular p 2 2 1 100.0 100.0 0.0))))
            (setq m (vla-Mirror3D p '(0.0 0.0 0.0) '(1.0 0.0 0.0) '(0.0 1.0 0.0)))
            (show "MIRROR" (vlax-curve-getEndPoint m))
            (setq c (vla-Copy p))
            (vla-ScaleEntity c '(0.0 0.0 0.0) 2.0)
            (show "SCALED" (vlax-curve-getEndPoint c))
            (setq l (vla-AddLine ms '(11.0 0.0 7.0) '(11.0 20.0 7.0)))
            (show "MEET" (vlax-safearray->list (vla-IntersectWith p l 0)))
            (entmake '((0 . "BLOCK") (2 . "B") (70 . 2) (10 0.0 0.0 0.0)))
            (entmake '((0 . "POINT") (10 0.0 0.0 0.0)))
            (entmake '((0 . "ENDBLK")))
            (entmake '((0 . "INSERT") (2 . "B") (66 . 1) (10 0.0 0.0 0.0)))
            (entmake '((0 . "ATTRIB") (2 . "T") (1 . "v") (10 1.0 0.0 0.0) (40 . 1.0)))
            (entmake '((0 . "SEQEND")))
            (setq b (vlax-ename->vla-object (entlast)))
            (vla-ArrayRectangular b 1 3 1 0.0 50.0 0.0)
            (vla-Move b '(0.0 0.0 0.0) '(0.0 7.0 0.0))
            "#,
        );
        assert!(out.contains("MOVED=(11.0 12.0 7.0)"), "{out}");
        assert!(out.contains("MADE=3"), "{out}");
        assert!(out.contains("MIRROR=(11.0 12.0 -7.0)"), "{out}");
        assert!(out.contains("SCALED=(22.0 24.0 14.0)"), "{out}");
        assert!(out.contains("MEET=(11.0 12.0 7.0)"), "{out}");
        let doc = host.document();
        let (mut polylines, mut tags) = (0, Vec::new());
        for ent in doc.entities() {
            match ent {
                EntityType::Polyline2D(p) => assert_eq!((p.elevation, p.vertices.len()), (5.0, 3)),
                EntityType::Polyline3D(p) => {
                    polylines += 1;
                    assert_eq!(p.vertices.len(), 3);
                }
                EntityType::Insert(i) => {
                    tags.extend(i.attributes.iter().map(|a| (a.insertion_point.x, a.insertion_point.y)));
                }
                _ => {}
            }
        }
        tags.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(polylines, 6, "{out}");
        assert_eq!(tags, [(1.0, 7.0), (51.0, 0.0), (101.0, 0.0)], "{out}");
        assert_all_host_valid(&host);
    }

    #[test]
    fn all_dimension_subtypes_entmake_entget_entmod() {
        let (out, host) = run_with_host(
            r#"
            ;; 2: Angular 2-line
            (setq d2 (entmakex '((0 . "DIMENSION") (70 . 2) (13 0.0 0.0 0.0) (14 10.0 0.0 0.0) (15 0.0 0.0 0.0) (10 0.0 10.0 0.0) (16 5.0 5.0 0.0))))
            (show "D2" (list (logand (cdr (assoc 70 (entget d2))) 7) (rtos (cdr (assoc 42 (entget d2))) 2 4)))

            ;; 3: Diameter
            (setq d3 (entmakex '((0 . "DIMENSION") (70 . 3) (10 10.0 0.0 0.0) (15 -10.0 0.0 0.0) (40 . 2.0))))
            (setq g3 (entget d3))
            (show "D3" (list (logand (cdr (assoc 70 g3)) 7) (rtos (cdr (assoc 42 g3)) 2 2) (cdr (assoc 40 g3))))
            (entmod (subst '(10 15.0 0.0 0.0) (assoc 10 g3) g3))
            (show "D3MOD" (rtos (cdr (assoc 42 (entget d3))) 2 2))

            ;; 4: Radius
            (setq d4 (entmakex '((0 . "DIMENSION") (70 . 4) (10 0.0 0.0 0.0) (15 6.0 8.0 0.0) (40 . 1.5))))
            (setq g4 (entget d4))
            (show "D4" (list (logand (cdr (assoc 70 g4)) 7) (rtos (cdr (assoc 42 g4)) 2 2)))
            (entmod (subst '(15 0.0 12.0 0.0) (assoc 15 g4) g4))
            (show "D4MOD" (rtos (cdr (assoc 42 (entget d4))) 2 2))

            ;; 5: Angular 3-point (90 deg = pi/2 = 1.5708)
            (setq d5 (entmakex '((0 . "DIMENSION") (70 . 5) (15 0.0 0.0 0.0) (13 10.0 0.0 0.0) (14 0.0 10.0 0.0) (10 5.0 5.0 0.0))))
            (show "D5" (list (logand (cdr (assoc 70 (entget d5))) 7) (rtos (cdr (assoc 42 (entget d5))) 2 4)))

            ;; 6: Ordinate X (70 = 6 + 64 = 70) and Y (70 = 6)
            (setq d6x (entmakex '((0 . "DIMENSION") (70 . 70) (10 0.0 0.0 0.0) (13 12.5 7.25 0.0) (14 12.5 20.0 0.0))))
            (setq d6y (entmakex '((0 . "DIMENSION") (70 . 6) (10 0.0 0.0 0.0) (13 12.5 7.25 0.0) (14 25.0 7.25 0.0))))
            (show "D6X" (list (cdr (assoc 70 (entget d6x))) (rtos (cdr (assoc 42 (entget d6x))) 2 2)))
            (show "D6Y" (list (cdr (assoc 70 (entget d6y))) (rtos (cdr (assoc 42 (entget d6y))) 2 2)))

            ;; LARGE_RADIAL_DIMENSION (jogged radius)
            (setq d9 (entmakex '((0 . "LARGE_RADIAL_DIMENSION") (10 0.0 0.0 0.0) (13 20.0 0.0 0.0) (14 8.0 0.0 0.0) (15 12.0 2.0 0.0))))
            (setq g9 (entget d9))
            (show "D9" (list (cdr (assoc 0 g9)) (rtos (cdr (assoc 42 g9)) 2 2)))

            ;; Degenerate radius / diameter / 3pt-angular refused
            (show "DBAD" (list
              (try-make '((0 . "DIMENSION") (70 . 4) (10 5.0 5.0 0.0) (15 5.0 5.0 0.0)))
              (try-make '((0 . "DIMENSION") (70 . 3) (10 5.0 5.0 0.0) (15 5.0 5.0 0.0)))
              (try-make '((0 . "DIMENSION") (70 . 5) (15 0.0 0.0 0.0) (13 0.0 0.0 0.0) (14 1.0 0.0 0.0) (10 1.0 1.0 0.0)))))
            "#,
        );
        assert!(out.contains(r#"D2=(2 "1.5708")"#), "{out}");
        assert!(out.contains(r#"D3=(3 "20" 2.0)"#), "{out}");
        assert!(out.contains(r#"D3MOD="25""#), "{out}");
        assert!(out.contains(r#"D4=(4 "10")"#), "{out}");
        assert!(out.contains(r#"D4MOD="12""#), "{out}");
        assert!(out.contains(r#"D5=(5 "1.5708")"#), "{out}");
        assert!(out.contains(r#"D6X=(70 "12.5")"#), "{out}");
        assert!(out.contains(r#"D6Y=(6 "7.25")"#), "{out}");
        assert!(out.contains(r#"D9=("LARGE_RADIAL_DIMENSION" "20")"#), "{out}");
        assert!(out.contains(r#"DBAD=("refused" "refused" "refused")"#), "{out}");
        assert_all_host_valid(&host);
    }

    #[test]
    fn plugin_version_bumped_to_0_6_0() {
        assert_eq!(crate::MANIFEST.version, "0.6.0");
        let manifest_toml = include_str!("../plugin.toml");
        assert!(manifest_toml.contains("version = \"0.6.0\""));
    }

    #[test]
    fn audit_edge_cases_objectnames_dimstyle_mesh_flags_and_rollbacks() {
        let (out, host) = run_with_host(
            r#"
            ;; 3D polyline ObjectName vs 2D polyline ObjectName, plus mesh flag refusal
            (entmake '((0 . "POLYLINE") (66 . 1) (70 . 8)))
            (entmake '((0 . "VERTEX") (10 0.0 0.0 0.0)))
            (entmake '((0 . "VERTEX") (10 1.0 2.0 3.0)))
            (entmake '((0 . "SEQEND")))
            (setq p3 (entlast))
            (show "P3OBJ" (vla-get-ObjectName (vlax-ename->vla-object p3)))
            (show "MESH" (list
              (try-make '((0 . "POLYLINE") (66 . 1) (70 . 16)))
              (try-make '((0 . "POLYLINE") (66 . 1) (70 . 64)))))

            ;; Dimension subtype ObjectNames + atomic rollback on degenerate entmod
            (setq dr (entmakex '((0 . "DIMENSION") (70 . 4) (10 0.0 0.0 0.0) (15 10.0 0.0 0.0))))
            (setq dd (entmakex '((0 . "DIMENSION") (70 . 3) (10 10.0 0.0 0.0) (15 -10.0 0.0 0.0))))
            (setq da (entmakex '((0 . "DIMENSION") (70 . 5) (15 0.0 0.0 0.0) (13 10.0 0.0 0.0) (14 0.0 10.0 0.0) (10 5.0 5.0 0.0))))
            (setq do (entmakex '((0 . "DIMENSION") (70 . 70) (10 0.0 0.0 0.0) (13 4.0 5.0 0.0) (14 4.0 10.0 0.0))))
            (setq darc (entmakex '((0 . "ARC_DIMENSION") (15 0.0 0.0 0.0) (13 10.0 0.0 0.0) (14 0.0 10.0 0.0) (10 9.0 9.0 0.0))))
            (setq dlrg (entmakex '((0 . "LARGE_RADIAL_DIMENSION") (10 0.0 0.0 0.0) (13 20.0 0.0 0.0) (14 8.0 0.0 0.0) (15 12.0 2.0 0.0))))
            (show "DOBJS" (list
              (vla-get-ObjectName (vlax-ename->vla-object dr))
              (vla-get-ObjectName (vlax-ename->vla-object dd))
              (vla-get-ObjectName (vlax-ename->vla-object da))
              (vla-get-ObjectName (vlax-ename->vla-object do))
              (vla-get-ObjectName (vlax-ename->vla-object darc))
              (vla-get-ObjectName (vlax-ename->vla-object dlrg))))

            ;; Degenerate entmod on radius dim (15 == 10) rolls back cleanly
            (setq drg (entget dr))
            (entmod (subst '(15 0.0 0.0 0.0) (assoc 15 drg) drg))
            (show "DRROLL" (rtos (cdr (assoc 42 (entget dr))) 2 2))

            ;; ARC_DIMENSION entmod recomputes measurement when extension points move
            (setq darcg (entget darc))
            (entmod (subst '(14 -10.0 0.0 0.0) (assoc 14 darcg) (subst '(10 0.0 12.0 0.0) (assoc 10 darcg) darcg)))
            (show "DARCMOD" (rtos (cdr (assoc 42 (entget darc))) 2 2))

            ;; Unknown DIMSTYLE refused on DIMENSION, LEADER, and TOLERANCE
            (show "BADDS" (list
              (try-make '((0 . "LEADER") (3 . "NoSuchStyle") (10 0.0 0.0 0.0) (10 5.0 0.0 0.0)))
              (try-make '((0 . "TOLERANCE") (3 . "NoSuchStyle") (10 0.0 0.0 0.0) (1 . "{\\Fgdt;j}%%v0.1")))
              (try-make '((0 . "DIMENSION") (3 . "NoSuchStyle") (70 . 4) (10 0.0 0.0 0.0) (15 10.0 0.0 0.0)))))

            ;; SOLID thickness (39) and normal (210) round-trip + MULTILEADER height (40) round-trip
            (setq s (entmakex '((0 . "SOLID") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0) (12 0.0 1.0 0.0) (13 1.0 1.0 0.0) (39 . 2.5))))
            (show "STHK" (list (cdr (assoc 39 (entget s))) (cdr (assoc 210 (entget s)))))
            (setq ml (entmakex '((0 . "MULTILEADER") (10 0.0 0.0 0.0) (10 5.0 5.0 0.0) (304 . "Hi") (40 . 3.0))))
            (setq mlg (entget ml))
            (entmod (subst '(40 . 5.5) (assoc 40 mlg) mlg))
            (show "MLH" (cdr (assoc 40 (entget ml))))
            "#,
        );
        assert!(out.contains(r#"P3OBJ="AcDb3dPolyline""#), "{out}");
        assert!(out.contains(r#"MESH=("refused" "refused")"#), "{out}");
        assert!(
            out.contains(r#"DOBJS=("AcDbRadialDimension" "AcDbDiametricDimension" "AcDb3PointAngularDimension" "AcDbOrdinateDimension" "AcDbArcDimension" "AcDbRadialDimensionLarge")"#),
            "{out}"
        );
        assert!(out.contains(r#"DRROLL="10""#), "{out}");
        assert!(out.contains(r#"DARCMOD="31.42""#), "{out}");
        assert!(out.contains(r#"BADDS=("refused" "refused" "refused")"#), "{out}");
        assert!(out.contains(r#"STHK=(2.5 (0.0 0.0 1.0))"#), "{out}");
        assert!(out.contains(r#"MLH=5.5"#), "{out}");
        assert_all_host_valid(&host);
    }
}
