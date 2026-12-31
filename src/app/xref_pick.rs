//! Fast sub-entity resolver for External References (XREFs) in Model/Layout space.
//!
//! Used by the `XLA` (`XLAYER`) command. Walks only the picked top-level
//! `INSERT` (or active-space XREF inserts on an open-area raster click) using
//! inverse block transforms (no document-wide explode), skips entities on
//! off/frozen layers, resolves layer `"0"` inheritance through nested block
//! `INSERT` containers (`entity[0] -> INSERT[XREF|Layer] -> XREF`), and
//! identifies whether the hit belongs to the direct XREF, a nested DWG XREF,
//! or a nested raster image (e.g. ECW/TIFF orthophoto).

use crate::app::OpenCADStudio;
use crate::io::xref_model::{RefKind, ReferenceEntry, UnloadKey};
use document::entities::Insert;
use document::objects::ObjectType;
use document::types::{Matrix3, Matrix4, Vector3};
use document::{Document, Entity, EntityType, Handle};
use glam::{DMat4, DVec3};
use rustc_hash::FxHashMap;
use std::collections::HashSet;

/// Resolved XREF sub-entity info returned by `XLA` (`XLAYER`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XrefPickInfo {
    /// Display name of the owning Xref (direct or nested).
    pub xref_name: String,
    /// Only a uniquely identified occurrence can be unloaded.
    pub unload_key: Option<UnloadKey>,
    /// True when the picked object belongs to a nested Xref or nested raster.
    pub is_nested: bool,
    /// Resolved Xref-dependent layer name in `doc.layers` (with layer-0 block inheritance).
    pub layer_name: Option<String>,
    /// Immediate parent Xref name when `is_nested` is true.
    pub parent_xref_name: Option<String>,
}

#[derive(Clone, Debug)]
struct ContainerFrame {
    block_name: String,
    insert_layer: String,
    is_top_xref: bool,
}

struct BestHit {
    /// World-space distance to the picked point (smaller is better).
    score: f64,
    /// True if this hit came from a background raster/underlay area rather
    /// than crisp vector geometry (vector wins ties within tolerance).
    is_area_media: bool,
    leaf_layer: String,
    raster_file: Option<String>,
    containers: Vec<ContainerFrame>,
}

fn mat4_to_dmat4(m: Matrix4) -> DMat4 {
    // document::types::Matrix4 is row-major `m.elements[row][col]` or flat?
    // Construct explicitly via basis vectors to stay independent of storage layout.
    let ex = m.transform_direction(Vector3::new(1.0, 0.0, 0.0));
    let ey = m.transform_direction(Vector3::new(0.0, 1.0, 0.0));
    let ez = m.transform_direction(Vector3::new(0.0, 0.0, 1.0));
    let t = m.transform_point(Vector3::ZERO);
    DMat4::from_cols(
        glam::DVec4::new(ex.x, ex.y, ex.z, 0.0),
        glam::DVec4::new(ey.x, ey.y, ey.z, 0.0),
        glam::DVec4::new(ez.x, ez.y, ez.z, 0.0),
        glam::DVec4::new(t.x, t.y, t.z, 1.0),
    )
}

fn insert_to_parent_dmat4(ins: &Insert, base_point: Vector3) -> DMat4 {
    let ocs = Matrix4::from_matrix3(Matrix3::arbitrary_axis(ins.normal));
    let p = ins.insert_point;
    let m = ocs
        * Matrix4::translation(p.x, p.y, p.z)
        * Matrix4::rotation_z(ins.rotation)
        * Matrix4::scaling(ins.x_scale(), ins.y_scale(), ins.z_scale())
        * Matrix4::translation(-base_point.x, -base_point.y, -base_point.z);
    mat4_to_dmat4(m)
}

fn block_base_point(doc: &Document, br_handle: Handle) -> Vector3 {
    if let Some(br) = doc.block_records.iter().find(|r| r.handle == br_handle) {
        if let Some(EntityType::Block(b)) = doc.get_entity(br.block_entity_handle) {
            return b.base_point;
        }
    }
    Vector3::ZERO
}

fn layer_visible(doc: &Document, name: &str) -> bool {
    match doc
        .layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
    {
        Some(layer) => !layer.flags.off && !layer.flags.frozen,
        None => true,
    }
}

fn existing_layer_ci(doc: &Document, candidate: &str) -> Option<String> {
    doc.layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(candidate))
        .map(|l| l.name.clone())
}

fn point_in_quad_2d(p: [f64; 2], corners: &[Vector3; 4]) -> bool {
    // Winding / half-plane test in XY for any convex parallelogram (handles
    // rotated or mirrored rasters cleanly).
    let mut sign = 0i8;
    for k in 0..4 {
        let a = corners[k];
        let b = corners[(k + 1) % 4];
        let cross = (b.x - a.x) * (p[1] - a.y) - (b.y - a.y) * (p[0] - a.x);
        if cross.abs() <= 1e-12 {
            continue;
        }
        let s = if cross > 0.0 { 1 } else { -1 };
        if sign == 0 {
            sign = s;
        } else if sign != s {
            return false;
        }
    }
    sign != 0
}

fn distance_to_bbox_xy(p: DVec3, min: Vector3, max: Vector3) -> f64 {
    let dx = if p.x < min.x {
        min.x - p.x
    } else if p.x > max.x {
        p.x - max.x
    } else {
        0.0
    };
    let dy = if p.y < min.y {
        min.y - p.y
    } else if p.y > max.y {
        p.y - max.y
    } else {
        0.0
    };
    dx.hypot(dy)
}

fn is_default_normal(n: Vector3) -> bool {
    n.x.abs() <= 1e-9 && n.y.abs() <= 1e-9 && (n.z - 1.0).abs() <= 1e-9
}

#[inline]
fn point_to_segment_dist_2d(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-24 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    let qx = ax + t * dx;
    let qy = ay + t * dy;
    (px - qx).hypot(py - qy)
}

#[inline]
fn outside_bbox_2d(
    px: f64,
    py: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    cutoff: f64,
) -> bool {
    if !cutoff.is_finite() {
        return false;
    }
    px < min_x - cutoff || px > max_x + cutoff || py < min_y - cutoff || py > max_y + cutoff
}

/// [`local_entity_distance_bounded`] of the polyline `pl`, which `entity` holds.
fn polyline_distance_bounded(
    entity: &EntityType,
    pl: &document::entities::LwPolyline,
    local_pt: DVec3,
    cutoff: f64,
) -> Option<(f64, bool)> {
    let n = pl.vertices.len();
    if n < 2 {
        return None;
    }
    let segs = if pl.is_closed { n } else { n - 1 };
    let mut best = f64::INFINITY;
    let mut has_near_bulge = false;
    for k in 0..segs {
        let a = &pl.vertices[k];
        let b = &pl.vertices[(k + 1) % n];
        let min_x = a.location.x.min(b.location.x);
        let max_x = a.location.x.max(b.location.x);
        let min_y = a.location.y.min(b.location.y);
        let max_y = a.location.y.max(b.location.y);
        let lim = best.min(cutoff);
        if a.bulge.abs() > 1e-9 {
            // Bulge arc can bow out up to chord_len * |bulge| / 2.
            let chord = (b.location.x - a.location.x).hypot(b.location.y - a.location.y);
            let pad = chord * a.bulge.abs().min(4.0) * 0.6;
            if !outside_bbox_2d(
                local_pt.x,
                local_pt.y,
                min_x - pad,
                min_y - pad,
                max_x + pad,
                max_y + pad,
                lim,
            ) {
                has_near_bulge = true;
            }
            continue;
        }
        if outside_bbox_2d(local_pt.x, local_pt.y, min_x, min_y, max_x, max_y, lim) {
            continue;
        }
        let d = point_to_segment_dist_2d(
            local_pt.x,
            local_pt.y,
            a.location.x,
            a.location.y,
            b.location.x,
            b.location.y,
        );
        if d < best {
            best = d;
        }
    }
    if has_near_bulge {
        if let Some(curve) = crate::entities::curve::entity_curve(entity) {
            if let Some(projected) =
                curve.plane.project([local_pt.x, local_pt.y, local_pt.z])
            {
                let d2 = ocs_geom::geom2d::closest_point(&curve.curve, projected).distance;
                if d2.is_finite() && d2 < best {
                    best = d2;
                }
            }
        }
    }
    (best.is_finite() && best <= cutoff).then_some((best, false))
}

/// [`local_entity_distance_bounded`] of an image: zero inside its outline.
fn image_distance_bounded(
    img: &document::entities::RasterImage,
    local_pt: DVec3,
    cutoff: f64,
) -> Option<(f64, bool)> {
    let corners = img.corners();
    let mut min_x = corners[0].x;
    let mut max_x = corners[0].x;
    let mut min_y = corners[0].y;
    let mut max_y = corners[0].y;
    for c in &corners[1..] {
        min_x = min_x.min(c.x);
        max_x = max_x.max(c.x);
        min_y = min_y.min(c.y);
        max_y = max_y.max(c.y);
    }
    if outside_bbox_2d(local_pt.x, local_pt.y, min_x, min_y, max_x, max_y, cutoff) {
        return None;
    }
    if point_in_quad_2d([local_pt.x, local_pt.y], &corners) {
        return Some((0.0, true));
    }
    let mut best = f64::INFINITY;
    for k in 0..4 {
        let a = corners[k];
        let b = corners[(k + 1) % 4];
        let d = point_to_segment_dist_2d(local_pt.x, local_pt.y, a.x, a.y, b.x, b.y);
        if d < best {
            best = d;
        }
    }
    (best.is_finite() && best <= cutoff).then_some((best, true))
}

/// Fast local-space distance test that rejects entities outside `cutoff` with
/// cheap 2D AABB checks before any curve construction or closest-point search.
fn local_entity_distance_bounded(
    entity: &EntityType,
    local_pt: DVec3,
    cutoff: f64,
) -> Option<(f64, bool)> {
    match entity {
        EntityType::Block(_)
        | EntityType::BlockEnd(_)
        | EntityType::Seqend(_)
        | EntityType::AttributeDefinition(_) => None,
        EntityType::Line(line) => {
            let min_x = line.start.x.min(line.end.x);
            let max_x = line.start.x.max(line.end.x);
            let min_y = line.start.y.min(line.end.y);
            let max_y = line.start.y.max(line.end.y);
            if outside_bbox_2d(local_pt.x, local_pt.y, min_x, min_y, max_x, max_y, cutoff) {
                return None;
            }
            let d = point_to_segment_dist_2d(
                local_pt.x,
                local_pt.y,
                line.start.x,
                line.start.y,
                line.end.x,
                line.end.y,
            );
            (d <= cutoff).then_some((d, false))
        }
        EntityType::Point(pt) => {
            if outside_bbox_2d(
                local_pt.x,
                local_pt.y,
                pt.location.x,
                pt.location.y,
                pt.location.x,
                pt.location.y,
                cutoff,
            ) {
                return None;
            }
            let d = (local_pt.x - pt.location.x).hypot(local_pt.y - pt.location.y);
            (d <= cutoff).then_some((d, false))
        }
        EntityType::Circle(circle) if is_default_normal(circle.normal) => {
            let r = circle.radius.abs();
            if outside_bbox_2d(
                local_pt.x,
                local_pt.y,
                circle.center.x - r,
                circle.center.y - r,
                circle.center.x + r,
                circle.center.y + r,
                cutoff,
            ) {
                return None;
            }
            let d = ((local_pt.x - circle.center.x).hypot(local_pt.y - circle.center.y) - r).abs();
            (d <= cutoff).then_some((d, false))
        }
        EntityType::Arc(arc) if is_default_normal(arc.normal) => {
            let r = arc.radius.abs();
            if outside_bbox_2d(
                local_pt.x,
                local_pt.y,
                arc.center.x - r,
                arc.center.y - r,
                arc.center.x + r,
                arc.center.y + r,
                cutoff,
            ) {
                return None;
            }
            if let Some(curve) = crate::entities::curve::entity_curve(entity) {
                if let Some(projected) = curve.plane.project([local_pt.x, local_pt.y, local_pt.z]) {
                    let d2 = ocs_geom::geom2d::closest_point(&curve.curve, projected).distance;
                    if d2.is_finite() && d2 <= cutoff {
                        return Some((d2, false));
                    }
                }
            }
            None
        }
        EntityType::LwPolyline(pl) if is_default_normal(pl.normal) => {
            polyline_distance_bounded(entity, pl, local_pt, cutoff)
        }
        EntityType::RasterImage(img) => {
            image_distance_bounded(img, local_pt, cutoff)
        }
        _ => {
            let bb = entity.bounding_box();
            let valid_bb = bb.min.x.is_finite()
                && bb.min.y.is_finite()
                && bb.max.x.is_finite()
                && bb.max.y.is_finite()
                && bb.min.x <= bb.max.x
                && bb.min.y <= bb.max.y;
            if valid_bb
                && outside_bbox_2d(
                    local_pt.x, local_pt.y, bb.min.x, bb.min.y, bb.max.x, bb.max.y, cutoff,
                )
            {
                return None;
            }
            if let Some(curve) = crate::entities::curve::entity_curve(entity) {
                if let Some(projected) = curve.plane.project([local_pt.x, local_pt.y, local_pt.z]) {
                    let d2 = ocs_geom::geom2d::closest_point(&curve.curve, projected).distance;
                    if d2.is_finite() && d2 <= cutoff {
                        return Some((d2, false));
                    }
                }
            }
            if valid_bb {
                let d = distance_to_bbox_xy(local_pt, bb.min, bb.max);
                let is_area = matches!(entity, EntityType::Hatch(_) | EntityType::Underlay(_));
                return (d <= cutoff).then_some((d, is_area));
            }
            None
        }
    }
}

/// Fast local-space XY bounding box for small nested blocks so thousands of
/// repeated symbol INSERTs inside a dense XREF are pruned in O(1) without
/// descending into their entities.
fn cached_small_block_bbox_xy(
    doc: &Document,
    br_handle: Handle,
    cache: &mut FxHashMap<Handle, Option<[f64; 4]>>,
    depth: usize,
) -> Option<[f64; 4]> {
    if let Some(&cached) = cache.get(&br_handle) {
        return cached;
    }
    if depth >= 4 {
        return None;
    }
    let br = doc.block_records.iter().find(|r| r.handle == br_handle)?;
    // Only precompute for small/medium symbol blocks (large nested XREF blocks
    // use per-entity cutoff rejection directly so we don't scan them twice).
    if br.entity_handles.len() > 256 {
        cache.insert(br_handle, None);
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    let mut extend_xy = |x0: f64, y0: f64, x1: f64, y1: f64| {
        if x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite() {
            min_x = min_x.min(x0.min(x1));
            min_y = min_y.min(y0.min(y1));
            max_x = max_x.max(x0.max(x1));
            max_y = max_y.max(y0.max(y1));
            any = true;
        }
    };
    for &eh in &br.entity_handles {
        let Some(entity) = doc.get_entity(eh) else {
            continue;
        };
        match entity {
            EntityType::Block(_)
            | EntityType::BlockEnd(_)
            | EntityType::Seqend(_)
            | EntityType::AttributeDefinition(_) => {}
            EntityType::Insert(child) => {
                let Some(child_br) = doc.block_records.get(&child.block_name) else {
                    cache.insert(br_handle, None);
                    return None;
                };
                let Some([cx0, cy0, cx1, cy1]) =
                    cached_small_block_bbox_xy(doc, child_br.handle, cache, depth + 1)
                else {
                    cache.insert(br_handle, None);
                    return None;
                };
                let base = block_base_point(doc, child_br.handle);
                let mat = insert_to_parent_dmat4(child, base);
                for &(cx, cy) in &[(cx0, cy0), (cx1, cy0), (cx1, cy1), (cx0, cy1)] {
                    let p = mat.transform_point3(DVec3::new(cx, cy, 0.0));
                    extend_xy(p.x, p.y, p.x, p.y);
                }
            }
            EntityType::Line(l) => extend_xy(l.start.x, l.start.y, l.end.x, l.end.y),
            EntityType::Point(pt) => {
                extend_xy(pt.location.x, pt.location.y, pt.location.x, pt.location.y)
            }
            EntityType::Circle(c) if is_default_normal(c.normal) => {
                let r = c.radius.abs();
                extend_xy(
                    c.center.x - r,
                    c.center.y - r,
                    c.center.x + r,
                    c.center.y + r,
                );
            }
            EntityType::LwPolyline(pl) if is_default_normal(pl.normal) => {
                let mut has_bulge = false;
                for v in &pl.vertices {
                    extend_xy(v.location.x, v.location.y, v.location.x, v.location.y);
                    if v.bulge.abs() > 1e-9 {
                        has_bulge = true;
                    }
                }
                if has_bulge {
                    let bb = entity.bounding_box();
                    extend_xy(bb.min.x, bb.min.y, bb.max.x, bb.max.y);
                }
            }
            _ => {
                let bb = entity.bounding_box();
                if bb.min.x <= bb.max.x && bb.min.y <= bb.max.y {
                    extend_xy(bb.min.x, bb.min.y, bb.max.x, bb.max.y);
                }
            }
        }
    }
    let result = any.then_some([min_x, min_y, max_x, max_y]);
    cache.insert(br_handle, result);
    result
}

/// The search for the object nearest `world_point` in a reference and the
/// blocks nested in it.
struct NearestSearch<'a> {
    doc: &'a Document,
    world_point: DVec3,
    /// Within it an object counts as picked.
    vector_tol: f64,
    /// Objects farther away are left out.
    max_world_dist: f64,
    containers: Vec<ContainerFrame>,
    visited_blocks: HashSet<String>,
    block_bboxes: FxHashMap<Handle, Option<[f64; 4]>>,
    best: Option<BestHit>,
}

impl NearestSearch<'_> {
    fn walk_insert(&mut self, insert: &Insert, parent_to_world: DMat4, is_top_xref: bool) {
        let Self { doc, vector_tol, max_world_dist, .. } = *self;
        let Some(br) = doc.block_records.get(&insert.block_name) else {
            return;
        };
        if br.entity_handles.is_empty() {
            return;
        }
        let key_upper = br.name.to_ascii_uppercase();
        if !self.visited_blocks.insert(key_upper.clone()) {
            return;
        }
        let base = block_base_point(doc, br.handle);
        let to_world = parent_to_world * insert_to_parent_dmat4(insert, base);
        if to_world.determinant().abs() <= 1e-18 {
            self.visited_blocks.remove(&key_upper);
            return;
        }
        let inv = to_world.inverse();
        let local_pt = inv.transform_point3(self.world_point);
        // Approximate uniform world scale factor so local distances compare fairly.
        let sx = to_world.x_axis.truncate().length();
        let sy = to_world.y_axis.truncate().length();
        let scale = sx.max(sy).max(1e-9);

        let current_world_cutoff = |best: &Option<BestHit>| -> f64 {
            match best.as_ref() {
                None => max_world_dist,
                Some(prev) if prev.is_area_media => max_world_dist.min(vector_tol.max(prev.score)),
                Some(prev) => max_world_dist.min(prev.score),
            }
        };

        // O(1) prune for small repeated nested blocks outside the current search radius.
        if !is_top_xref {
            if let Some([bx0, by0, bx1, by1]) =
                cached_small_block_bbox_xy(doc, br.handle, &mut self.block_bboxes, 0)
            {
                let cutoff_local = current_world_cutoff(&self.best) / scale;
                if outside_bbox_2d(local_pt.x, local_pt.y, bx0, by0, bx1, by1, cutoff_local) {
                    self.visited_blocks.remove(&key_upper);
                    return;
                }
            }
        }

        self.containers.push(ContainerFrame {
            block_name: br.name.clone(),
            insert_layer: insert.common.layer.clone(),
            is_top_xref,
        });

        for &eh in &br.entity_handles {
            let Some(entity) = doc.get_entity(eh) else {
                continue;
            };
            let layer = &entity.common().layer;
            if !layer.eq_ignore_ascii_case("0") && !layer_visible(doc, layer) {
                continue;
            }
            if let EntityType::Insert(child_ins) = entity {
                self.walk_insert(child_ins, to_world, false);
                continue;
            }
            let world_cutoff = current_world_cutoff(&self.best);
            let cutoff_local = world_cutoff / scale;
            let Some((local_dist, is_area_media)) =
                local_entity_distance_bounded(entity, local_pt, cutoff_local)
            else {
                continue;
            };
            let world_dist = local_dist * scale;
            if world_dist > max_world_dist {
                continue;
            }
            let better = match self.best.as_ref() {
                None => true,
                Some(prev) => {
                    if prev.is_area_media && !is_area_media {
                        // Vector geometry directly under the cursor beats a background
                        // raster/hatch; a distant vector line does not.
                        world_dist <= vector_tol || world_dist < prev.score
                    } else if !prev.is_area_media && is_area_media {
                        // An area hit directly under the cursor beats a faraway vector.
                        prev.score > vector_tol && world_dist < prev.score
                    } else {
                        world_dist < prev.score
                    }
                }
            };
            if better {
                let raster_file = match entity {
                    EntityType::RasterImage(img) => img
                        .definition_handle
                        .and_then(|h| doc.objects.get(&h))
                        .and_then(|o| match o {
                            ObjectType::ImageDefinition(def) => Some(def.file_name.clone()),
                            _ => None,
                        }),
                    _ => None,
                };
                self.best = Some(BestHit {
                    score: world_dist,
                    is_area_media,
                    leaf_layer: layer.clone(),
                    raster_file,
                    containers: self.containers.clone(),
                });
            }
        }

        self.containers.pop();
        self.visited_blocks.remove(&key_upper);
    }
}

fn resolve_layer_from_hit(doc: &Document, hit: &BestHit, top_xref_name: &str) -> Option<String> {
    // Build candidate list from innermost entity outward through non-top-XREF
    // INSERT containers.
    let mut candidates: Vec<String> = Vec::new();
    let mut push_uniq = |s: &str| {
        if !s.is_empty() && !candidates.iter().any(|c| c.eq_ignore_ascii_case(s)) {
            candidates.push(s.to_string());
        }
    };
    push_uniq(&hit.leaf_layer);
    for frame in hit.containers.iter().rev() {
        if !frame.is_top_xref {
            push_uniq(&frame.insert_layer);
        }
    }

    // 1. Prefer first non-"0" layer candidate (solves geometry on layer 0 inside
    //    a block whose INSERT sits on e.g. `XREF|ControlPoints`).
    for cand in &candidates {
        if cand.eq_ignore_ascii_case("0") {
            continue;
        }
        if cand.contains('|') {
            if let Some(exact) = existing_layer_ci(doc, cand) {
                return Some(exact);
            }
        }
        if let Some(prefixed) = existing_layer_ci(doc, &format!("{top_xref_name}|{cand}")) {
            return Some(prefixed);
        }
        if let Some(exact) = existing_layer_ci(doc, cand) {
            return Some(exact);
        }
    }

    // 2. Fallback to `<xref>|0` or `"0"` if everything lies on layer 0.
    if let Some(zero) = existing_layer_ci(doc, &format!("{top_xref_name}|0")) {
        return Some(zero);
    }
    None
}

fn file_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Follow the full qualified block or layer prefix. Matching only the last
/// component could unload a same-named drawing under a different parent.
fn nested_drawing<'a>(
    entries: &'a [ReferenceEntry],
    root: u64,
    root_name: &str,
    path: &str,
) -> Option<&'a ReferenceEntry> {
    let mut parts = path.split('|');
    if !parts.next()?.eq_ignore_ascii_case(root_name) {
        return None;
    }
    let mut parent = root;
    let mut found = None;
    for name in parts {
        let row = entries.iter().find(|e| {
            e.parent_key == Some(parent)
                && e.kind == RefKind::DwgXref
                && e.name.eq_ignore_ascii_case(name)
        })?;
        parent = row.key;
        found = Some(row);
    }
    found
}

/// Resolve the XREF sub-entity, effective XREF layer, and owning direct/nested
/// reference at `world_point` inside top-level `INSERT` `top_handle`.
/// `vector_tol` is the world-space tolerance within which vector geometry takes
/// priority over background raster/hatch media.
pub fn resolve_xref_pick(
    doc: &Document,
    top_handle: Handle,
    world_point: DVec3,
    vector_tol: f64,
    entries: &[ReferenceEntry],
) -> Option<XrefPickInfo> {
    resolve_xref_pick_scored(doc, top_handle, world_point, vector_tol, entries, true)
        .map(|(info, _, _)| info)
}

/// Internal scored resolver used by both direct entity picks (`allow_fallback = true`)
/// and open-area point picks (`allow_fallback = false`, scanning all top-level XREFs).
fn resolve_xref_pick_scored(
    doc: &Document,
    top_handle: Handle,
    world_point: DVec3,
    vector_tol: f64,
    entries: &[ReferenceEntry],
    allow_fallback: bool,
) -> Option<(XrefPickInfo, f64, bool)> {
    let EntityType::Insert(top_insert) = doc.get_entity(top_handle)? else {
        return None;
    };
    let top_br = doc.block_records.get(&top_insert.block_name)?;
    if !top_br.flags.is_xref && !top_br.flags.is_xref_overlay {
        return None;
    }

    let mut search = NearestSearch {
        doc,
        world_point,
        vector_tol,
        max_world_dist: (vector_tol * 4.0).max(1e-3),
        containers: Vec::new(),
        visited_blocks: HashSet::new(),
        block_bboxes: FxHashMap::default(),
        best: None,
    };
    search.walk_insert(top_insert, DMat4::IDENTITY, true);
    if search.best.is_none() && allow_fallback {
        search.max_world_dist = f64::INFINITY;
        search.walk_insert(top_insert, DMat4::IDENTITY, true);
    }

    let top_key = top_br.handle.value();
    let top_name = top_br.name.clone();
    let Some(hit) = search.best else {
        if !allow_fallback {
            return None;
        }
        return Some((
            XrefPickInfo {
                xref_name: top_name,
                unload_key: None,
                is_nested: false,
                layer_name: None,
                parent_xref_name: None,
            },
            f64::INFINITY,
            false,
        ));
    };

    let score = hit.score;
    let is_area_media = hit.is_area_media;
    let layer_name = resolve_layer_from_hit(doc, &hit, &top_name);
    let layer_owner = layer_name
        .as_deref()
        .and_then(|layer| layer.rsplit_once('|'))
        .map(|(owner, _)| owner);
    let nested = hit
        .containers
        .iter()
        .rev()
        .filter(|frame| !frame.is_top_xref)
        .find_map(|frame| nested_drawing(entries, top_key, &top_name, &frame.block_name))
        .or_else(|| nested_drawing(entries, top_key, &top_name, layer_owner?));

    let info = if let Some(path) = &hit.raster_file {
        let parent = nested.map_or(top_key, |e| e.key);
        let base = file_basename(path);
        let images = entries
            .iter()
            .filter(|e| e.parent_key == Some(parent) && e.kind == RefKind::Image);
        // Prefer a complete path. A basename alone is safe only if unique.
        let mut exact = images.clone().filter(|e| {
            e.saved_path.eq_ignore_ascii_case(path)
                || e.found_at
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(path))
        });
        let image = if let Some(first) = exact.next() {
            exact.next().is_none().then_some(first)
        } else {
            let mut matching = images.filter(|e| {
                file_basename(&e.saved_path).eq_ignore_ascii_case(base)
                    || e.name.eq_ignore_ascii_case(base)
            });
            matching.next().filter(|_| matching.next().is_none())
        };
        XrefPickInfo {
            xref_name: image.map_or_else(|| base.to_owned(), |e| e.name.clone()),
            unload_key: image.map(|e| UnloadKey::Nested(e.key)),
            is_nested: true,
            layer_name,
            parent_xref_name: Some(nested.map_or(top_name, |e| e.name.clone())),
        }
    } else if let Some(entry) = nested {
        XrefPickInfo {
            xref_name: entry.name.clone(),
            unload_key: Some(UnloadKey::Nested(entry.key)),
            is_nested: true,
            layer_name,
            parent_xref_name: entry
                .parent_key
                .and_then(|key| {
                    entries
                        .iter()
                        .find(|e| e.key == key)
                        .map(|e| e.name.clone())
                })
                .or(Some(top_name)),
        }
    } else {
        // An uncached nested layer must never fall back to unloading the root.
        let unresolved = layer_owner.is_some_and(|prefix| prefix.contains('|'));
        XrefPickInfo {
            xref_name: top_name,
            unload_key: (!unresolved).then_some(UnloadKey::Direct(top_key)),
            is_nested: false,
            layer_name,
            parent_xref_name: None,
        }
    };
    Some((info, score, is_area_media))
}

impl OpenCADStudio {
    /// Collect reference entries for `XLA` purely from RAM (zero filesystem
    /// `stat()` calls and zero full-document entity scans).
    fn xref_entries_in_memory(&self, i: usize, root_handles: &[Handle]) -> Vec<ReferenceEntry> {
        let tab = &self.tabs[i];
        if self.xref_ui.xref_manager.source_tab_id == Some(tab.id)
            && !self.xref_ui.xref_manager.entries.is_empty()
        {
            return self.xref_ui.xref_manager.entries.clone();
        }
        let doc = &tab.scene.session.document;
        let mut entries = Vec::new();
        for &rh in root_handles {
            let Some(br) = doc.block_records.iter().find(|b| b.handle == rh) else {
                continue;
            };
            let key = br.handle.value();
            let mut root = ReferenceEntry::new(key, br.name.clone(), RefKind::DwgXref);
            root.saved_path = br.xref_path.clone();
            entries.push(root);
            entries.extend(crate::io::xref::cached_nested_entries_for_root(
                doc,
                key,
                &br.xref_path,
            ));
        }
        entries
    }

    fn xref_vector_tol(&self, i: usize) -> f64 {
        // Estimate a ~10px pick aperture in world units from the active camera
        // so clicking a vector line over an orthophoto selects the vector line,
        // while clicking open orthophoto area selects the nested raster tile.
        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let cam = self.tabs[i].scene.view_state.camera.borrow();
        let world_h = (cam.ortho_size() as f64).max(1e-3);
        if vh > 1.0 && vw > 1.0 {
            (world_h / vh as f64) * 10.0
        } else {
            1.0
        }
    }

    fn direct_media_pick_info(doc: &Document, entity: &EntityType) -> Option<XrefPickInfo> {
        match entity {
            EntityType::RasterImage(img) => {
                let def_h = img.definition_handle?;
                let name = doc
                    .objects
                    .get(&def_h)
                    .and_then(|o| match o {
                        ObjectType::ImageDefinition(def) => {
                            Some(file_basename(&def.file_name).to_string())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| file_basename(&img.file_path).to_string());
                Some(XrefPickInfo {
                    xref_name: name,
                    unload_key: Some(UnloadKey::Direct(def_h.value())),
                    is_nested: false,
                    layer_name: existing_layer_ci(doc, &img.common.layer),
                    parent_xref_name: None,
                })
            }
            EntityType::Underlay(underlay) if underlay.definition_handle.is_valid() => {
                let def_h = underlay.definition_handle;
                let name = doc
                    .objects
                    .get(&def_h)
                    .and_then(|o| match o {
                        ObjectType::UnderlayDefinition(def) => {
                            if !def.name.trim().is_empty() {
                                Some(def.name.clone())
                            } else {
                                Some(file_basename(&def.file_path).to_string())
                            }
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "Underlay".to_string());
                Some(XrefPickInfo {
                    xref_name: name,
                    unload_key: Some(UnloadKey::Direct(def_h.value())),
                    is_nested: false,
                    layer_name: existing_layer_ci(doc, &underlay.common.layer),
                    parent_xref_name: None,
                })
            }
            _ => None,
        }
    }

    /// Resolve an XREF sub-entity for a known picked top-level entity `handle`
    /// and world pick point `world_point` (used by `XLA`).
    pub(in crate::app) fn resolve_xref_at_handle_point(
        &self,
        i: usize,
        handle: Handle,
        world_point: DVec3,
    ) -> Option<XrefPickInfo> {
        let doc = &self.tabs[i].scene.session.document;
        let entity = doc.get_entity(handle)?;
        if let Some(media) = Self::direct_media_pick_info(doc, entity) {
            return Some(media);
        }
        let EntityType::Insert(ins) = entity else {
            return None;
        };
        let br = doc.block_records.get(&ins.block_name)?;
        if !br.flags.is_xref && !br.flags.is_xref_overlay {
            return None;
        }
        let entries = self.xref_entries_in_memory(i, &[br.handle]);
        let vector_tol = self.xref_vector_tol(i);
        resolve_xref_pick(doc, handle, world_point, vector_tol, &entries)
    }

    /// Fallback resolver for `XLA` when clicking open interior area (e.g. an
    /// ECW/TIFF orthophoto raster inside an XREF where no vector border sits
    /// under the pick box).
    pub(in crate::app) fn resolve_xref_at_world_point(
        &self,
        i: usize,
        world_point: DVec3,
    ) -> Option<XrefPickInfo> {
        let tab = &self.tabs[i];
        let doc = &tab.scene.session.document;
        let space_owner = tab.scene.interaction_block_handle();
        let space_handles: Vec<Handle> = doc
            .block_records
            .iter()
            .find(|br| br.handle == space_owner)
            .map(|br| br.entity_handles.clone())
            .unwrap_or_default();

        let mut top_xrefs: Vec<(Handle, Handle)> = Vec::new();
        let mut direct_media: Vec<Handle> = Vec::new();
        for eh in space_handles {
            let Some(e) = doc.get_entity(eh) else {
                continue;
            };
            if !layer_visible(doc, &e.common().layer) {
                continue;
            }
            match e {
                EntityType::Insert(ins) => {
                    let Some(br) = doc.block_records.get(&ins.block_name) else {
                        continue;
                    };
                    if (br.flags.is_xref || br.flags.is_xref_overlay)
                        && !br.entity_handles.is_empty()
                        && !tab.xref_unloaded.is_unloaded(br.handle.value())
                    {
                        top_xrefs.push((ins.common.handle, br.handle));
                    }
                }
                EntityType::RasterImage(img)
                    if img
                        .definition_handle
                        .is_some_and(|dh| !tab.xref_unloaded.is_unloaded(dh.value())) =>
                {
                    direct_media.push(eh);
                }
                EntityType::Underlay(u)
                    if u.definition_handle.is_valid()
                        && !tab.xref_unloaded.is_unloaded(u.definition_handle.value()) =>
                {
                    direct_media.push(eh);
                }
                _ => {}
            }
        }
        if top_xrefs.is_empty() && direct_media.is_empty() {
            return None;
        }
        let root_brs: Vec<Handle> = top_xrefs.iter().map(|&(_, br_h)| br_h).collect();
        let entries = self.xref_entries_in_memory(i, &root_brs);
        let vector_tol = self.xref_vector_tol(i);
        let max_vector_dist = vector_tol * 2.0;

        let mut best: Option<(XrefPickInfo, f64, bool)> = None;
        for (handle, _) in top_xrefs {
            let Some((info, score, is_area)) =
                resolve_xref_pick_scored(doc, handle, world_point, vector_tol, &entries, false)
            else {
                continue;
            };
            if is_area {
                if score > 1e-6 {
                    continue;
                }
            } else if score > max_vector_dist {
                continue;
            }
            let replace = match &best {
                None => true,
                Some((_, best_score, best_area)) => match (*best_area, is_area) {
                    (true, false) => score <= vector_tol,
                    (false, true) => *best_score > vector_tol,
                    _ => score < *best_score,
                },
            };
            if replace {
                best = Some((info, score, is_area));
            }
        }
        if best.is_none() || best.as_ref().is_some_and(|(_, s, a)| *a && *s > 1e-6) {
            for mh in direct_media {
                let Some(e) = doc.get_entity(mh) else {
                    continue;
                };
                if let Some((d, true)) = local_entity_distance_bounded(e, world_point, 1e-6) {
                    if d <= 1e-6 {
                        if let Some(info) = Self::direct_media_pick_info(doc, e) {
                            best = Some((info, d, true));
                            break;
                        }
                    }
                }
            }
        }
        best.map(|(info, _, _)| info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::xref_model::child_key;
    use document::entities::{Line, RasterImage};
    use document::objects::ImageDefinition;
    use document::tables::{BlockRecord, Layer};

    fn add_to_block(
        doc: &mut Document,
        mut entity: EntityType,
        owner_h: Handle,
        block_name: &str,
    ) -> Handle {
        entity.common_mut().owner_handle = owner_h;
        let h = doc.add_entity(entity).unwrap();
        if let Some(br) = doc.block_records.get_mut(block_name) {
            if !br.entity_handles.contains(&h) {
                br.entity_handles.push(h);
            }
        }
        h
    }

    fn make_doc_with_xref_and_nested_block() -> (Document, Handle, u64) {
        let mut doc = Document::new();
        let model_h = doc.block_records.get("*Model_Space").unwrap().handle;

        // Dependent layers in host doc.
        let mut lay_bore = Layer::new("Site|ControlPoints");
        lay_bore.handle = doc.allocate_handle();
        let _ = doc.layers.add(lay_bore);

        let mut lay_road = Layer::new("Site|Roads|Edges");
        lay_road.handle = doc.allocate_handle();
        let _ = doc.layers.add(lay_road);

        // Nested regular block inside XREF containing a line on layer "0".
        let mut sym_br = BlockRecord::new("Site|Marker");
        sym_br.handle = doc.allocate_handle();
        sym_br.flags.is_external = true;
        let sym_h = sym_br.handle;
        let _ = doc.block_records.add(sym_br);

        let mut sym_line =
            Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        sym_line.common.layer = "0".into();
        add_to_block(&mut doc, EntityType::Line(sym_line), sym_h, "Site|Marker");

        // Nested XREF block `Site|Roads` containing a line on `Site|Roads|Edges`.
        let mut road_br = BlockRecord::new("Site|Roads");
        road_br.handle = doc.allocate_handle();
        road_br.flags.is_external = true;
        let road_h = road_br.handle;
        let _ = doc.block_records.add(road_br);

        let mut road_line =
            Line::from_points(Vector3::new(0.0, 50.0, 0.0), Vector3::new(10.0, 50.0, 0.0));
        road_line.common.layer = "Site|Roads|Edges".into();
        add_to_block(&mut doc, EntityType::Line(road_line), road_h, "Site|Roads");

        // Top-level XREF block `Site`.
        let mut site_br = BlockRecord::new("Site");
        site_br.handle = doc.allocate_handle();
        site_br.flags.is_xref = true;
        site_br.xref_path = "Site.dwg".into();
        let site_h = site_br.handle;
        let _ = doc.block_records.add(site_br);

        // Place `Site|Marker` on `Site|ControlPoints` at origin.
        let mut sym_ins = Insert::new("Site|Marker", Vector3::ZERO);
        sym_ins.common.layer = "Site|ControlPoints".into();
        add_to_block(&mut doc, EntityType::Insert(Box::new(sym_ins)), site_h, "Site");

        // Place `Site|Roads` at origin.
        let mut road_ins = Insert::new("Site|Roads", Vector3::ZERO);
        road_ins.common.layer = "0".into();
        add_to_block(&mut doc, EntityType::Insert(Box::new(road_ins)), site_h, "Site");

        // Place top-level `Site` in model space.
        let top_ins = Insert::new("Site", Vector3::ZERO);
        let top_h = add_to_block(
            &mut doc,
            EntityType::Insert(Box::new(top_ins)),
            model_h,
            "*Model_Space",
        );

        (doc, top_h, site_h.value())
    }

    #[test]
    fn resolves_layer_zero_inside_nested_block_to_insert_xref_layer() {
        let (doc, top_h, site_key) = make_doc_with_xref_and_nested_block();
        let entries = vec![ReferenceEntry::new(site_key, "Site", RefKind::DwgXref)];
        let info = resolve_xref_pick(&doc, top_h, DVec3::new(5.0, 0.0, 0.0), 1.0, &entries)
            .expect("xref pick resolves");
        assert_eq!(info.xref_name, "Site");
        assert_eq!(info.unload_key, Some(UnloadKey::Direct(site_key)));
        assert!(!info.is_nested);
        assert_eq!(info.layer_name.as_deref(), Some("Site|ControlPoints"));
    }

    #[test]
    fn resolves_nested_dwg_xref_and_its_child_key() {
        let (doc, top_h, site_key) = make_doc_with_xref_and_nested_block();
        let nested_key = child_key(site_key, "Roads", "Roads.dwg");
        let mut nested = ReferenceEntry::new(nested_key, "Roads", RefKind::DwgXref);
        nested.parent_key = Some(site_key);
        nested.saved_path = "Roads.dwg".into();
        let entries = vec![
            ReferenceEntry::new(site_key, "Site", RefKind::DwgXref),
            nested,
        ];
        let info = resolve_xref_pick(&doc, top_h, DVec3::new(5.0, 50.0, 0.0), 1.0, &entries)
            .expect("nested xref pick resolves");
        assert_eq!(info.xref_name, "Roads");
        assert_eq!(info.unload_key, Some(UnloadKey::Nested(nested_key)));
        assert!(info.is_nested);
        assert_eq!(info.parent_xref_name.as_deref(), Some("Site"));
        assert_eq!(info.layer_name.as_deref(), Some("Site|Roads|Edges"));
    }

    #[test]
    fn a_matching_child_in_another_branch_is_never_an_unload_target() {
        let (doc, top, root) = make_doc_with_xref_and_nested_block();
        let mut other = ReferenceEntry::new(700, "Other", RefKind::DwgXref);
        other.parent_key = Some(root);
        let mut wrong = ReferenceEntry::new(701, "Roads", RefKind::DwgXref);
        wrong.parent_key = Some(other.key);
        let mut entries = vec![other, wrong];
        let point = DVec3::new(5.0, 50.0, 0.0);
        let unresolved = resolve_xref_pick(&doc, top, point, 1.0, &entries).unwrap();
        assert_eq!(unresolved.layer_name.as_deref(), Some("Site|Roads|Edges"));
        assert_eq!(unresolved.unload_key, None);

        let mut correct = ReferenceEntry::new(702, "Roads", RefKind::DwgXref);
        correct.parent_key = Some(root);
        entries.push(correct);
        let info = resolve_xref_pick(&doc, top, point, 1.0, &entries).unwrap();
        assert_eq!(info.unload_key, Some(UnloadKey::Nested(702)));
    }

    #[test]
    fn skips_hidden_xref_layer_and_resolves_nested_raster_image() {
        let (mut doc, top_h, site_key) = make_doc_with_xref_and_nested_block();
        let site_h = Handle::new(site_key);
        // Hide the vector layer at y=0.
        doc.layers.get_mut("Site|ControlPoints").unwrap().flags.off = true;

        // Add a nested ECW raster image inside `Site` covering [0..20, -10..10].
        let mut def = ImageDefinition::new("grid.tif");
        def.handle = doc.allocate_handle();
        let def_h = def.handle;
        doc.objects.insert(def_h, ObjectType::ImageDefinition(def));
        let mut img = RasterImage::new("grid.tif", Vector3::new(0.0, -10.0, 0.0), 20.0, 20.0);
        img.definition_handle = Some(def_h);
        add_to_block(&mut doc, EntityType::RasterImage(Box::new(img)), site_h, "Site");

        let img_key = child_key(site_key, "\0IMAGE:99", "grid.tif");
        let mut img_entry = ReferenceEntry::new(img_key, "grid.tif", RefKind::Image);
        img_entry.parent_key = Some(site_key);
        img_entry.saved_path = "grid.tif".into();
        let entries = vec![
            ReferenceEntry::new(site_key, "Site", RefKind::DwgXref),
            img_entry,
        ];

        let info = resolve_xref_pick(&doc, top_h, DVec3::new(5.0, 0.0, 0.0), 1.0, &entries)
            .expect("nested raster pick resolves");
        assert_eq!(info.xref_name, "grid.tif");
        assert_eq!(info.unload_key, Some(UnloadKey::Nested(img_key)));
        assert!(info.is_nested);
        let mut ambiguous = entries.clone();
        let mut second_image = entries[1].clone();
        second_image.key = child_key(site_key, "\0IMAGE:100", "grid.tif");
        ambiguous.push(second_image);
        let info =
            resolve_xref_pick(&doc, top_h, DVec3::new(5.0, 0.0, 0.0), 1.0, &ambiguous).unwrap();
        assert_eq!(info.unload_key, None);
    }
}
