//! Boxes of entities and block references, measured through their block
//! definitions so a reference counts what it draws.

use crate::display::wire_model::WireModel;

/// Copy/paste anchor: the lower-left corner of the bounding box that encloses
/// every copied entity. Standard clipboard behaviour puts this corner under the
/// cursor at paste time, so the whole selection drops down-and-right of the pick.
///
/// Unions each entity's own bounding box (O(entities)) rather than averaging
/// every tessellated wire vertex, which cost O(total geometry) and stalled a
/// whole-drawing copy. The per-entity `min` corners give the exact enclosing
/// box's lower-left.
///
/// A block reference's own `bounding_box()` is only its insertion point, which
/// can lie far from what it draws (a block drawn in survey coordinates and
/// inserted at their negative), so references are measured through their block
/// definition instead.
pub fn entities_lower_left_by_bbox(
    doc: &document::Document,
    handles: &[document::Handle],
) -> glam::DVec3 {
    let mut blocks = rustc_hash::FxHashMap::default();
    let mut min = glam::DVec3::splat(f64::INFINITY);
    let mut any = false;
    for &h in handles {
        let Some(e) = doc.get_entity(h) else { continue };
        let bb = match e {
            document::EntityType::Insert(insert) => insert_bounds(doc, insert, &mut blocks, 0)
                .unwrap_or_else(|| e.as_entity().bounding_box()),
            _ => {
                let (lo, hi) = entity_bounds(e);
                document::types::BoundingBox3D::new(
                    document::types::Vector3::new(lo[0], lo[1], lo[2]),
                    document::types::Vector3::new(hi[0], hi[1], hi[2]),
                )
            }
        };
        // A region with an empty body (and any entity that does not measure
        // itself) reports the all-zero default box, not a place.
        if is_default_box(&bb) {
            continue;
        }
        let lo = glam::DVec3::new(bb.min.x, bb.min.y, bb.min.z);
        if lo.x.is_finite() && lo.y.is_finite() && lo.z.is_finite() {
            min = min.min(lo);
            any = true;
        }
    }
    if any {
        min
    } else {
        glam::DVec3::ZERO
    }
}

type BlockBounds = rustc_hash::FxHashMap<String, Option<document::types::BoundingBox3D>>;

/// Box enclosing every listed entity, measured through block definitions so a
/// reference contributes what it draws and not just its insertion point.
pub fn entities_bounds(
    doc: &document::Document,
    handles: &[document::Handle],
) -> Option<document::types::BoundingBox3D> {
    let mut blocks = rustc_hash::FxHashMap::default();
    let mut out: Option<document::types::BoundingBox3D> = None;
    for &handle in handles {
        let Some(entity) = doc.get_entity(handle) else {
            continue;
        };
        let bb = match entity {
            document::EntityType::Insert(insert) => {
                insert_bounds(doc, insert, &mut blocks, 0).unwrap_or_default()
            }
            _ => {
                let (lo, hi) = entity_bounds(entity);
                document::types::BoundingBox3D::new(
                    document::types::Vector3::new(lo[0], lo[1], lo[2]),
                    document::types::Vector3::new(hi[0], hi[1], hi[2]),
                )
            }
        };
        if is_default_box(&bb) {
            continue;
        }
        include(&mut out, bb.min);
        include(&mut out, bb.max);
    }
    out
}

/// Nesting deeper than this is treated as a cycle.
const MAX_BLOCK_NESTING: usize = 32;

/// World box of a block reference: its block's box (relative to the block's
/// base point) carried through the reference's transform for every MINSERT
/// cell, plus its attributes. `None` when nothing in it can be measured.
fn insert_bounds(
    doc: &document::Document,
    insert: &document::entities::Insert,
    blocks: &mut BlockBounds,
    depth: usize,
) -> Option<document::types::BoundingBox3D> {
    let mut out = None;
    if let Some(local) = block_bounds(doc, &insert.block_name, blocks, depth) {
        // MINSERT cells differ only in their insertion point and the grid is
        // affine, so the four corner cells span the whole array.
        let cells = if insert.is_minsert() {
            let points = insert.array_points();
            let columns = (insert.column_count as usize).max(1);
            [
                0,
                columns - 1,
                points.len().saturating_sub(columns),
                points.len().saturating_sub(1),
            ]
            .iter()
            .filter_map(|&k| points.get(k).copied())
            .collect::<Vec<_>>()
        } else {
            vec![insert.insert_point]
        };
        let mut placed = insert.clone();
        for cell in cells {
            placed.insert_point = cell;
            let transform = placed.get_transform();
            for corner in box_corners(&local) {
                include(&mut out, transform.apply(corner));
            }
        }
    }
    for attribute in &insert.attributes {
        let bb = document::Entity::bounding_box(attribute);
        if !is_default_box(&bb) {
            include(&mut out, bb.min);
            include(&mut out, bb.max);
        }
    }
    out
}

/// World box of one block reference, measured through its definition.
pub fn insert_world_bounds(
    doc: &document::Document,
    insert: &document::entities::Insert,
) -> Option<document::types::BoundingBox3D> {
    insert_bounds(doc, insert, &mut BlockBounds::default(), 0)
}

/// Box of the named block definition's contents, relative to its base point.
pub fn block_definition_bounds(
    doc: &document::Document,
    name: &str,
) -> Option<document::types::BoundingBox3D> {
    block_bounds(doc, name, &mut BlockBounds::default(), 0)
}

/// Box of a block definition's contents, relative to its base point. Attribute
/// definitions are left out: a reference draws its attributes instead.
fn block_bounds(
    doc: &document::Document,
    name: &str,
    blocks: &mut BlockBounds,
    depth: usize,
) -> Option<document::types::BoundingBox3D> {
    if let Some(known) = blocks.get(name) {
        return *known;
    }
    if depth >= MAX_BLOCK_NESTING {
        return None;
    }
    // Placeholder while measuring, so a block that contains itself ends.
    blocks.insert(name.to_string(), None);
    let record = doc.block_records.get(name)?;
    // The one place the base-point convention lives (dynamic blocks' BASEPOINT
    // parameter included).
    let base = crate::entities::block_ref::block_base_point(doc, name);
    let mut out = None;
    for &h in &record.entity_handles {
        let Some(e) = doc.get_entity(h) else { continue };
        let bb = match e {
            document::EntityType::AttributeDefinition(_) => continue,
            document::EntityType::Insert(nested) => {
                match insert_bounds(doc, nested, blocks, depth + 1) {
                    Some(bb) => bb,
                    None => continue,
                }
            }
            _ => acis_entity_bounds(e).unwrap_or_else(|| e.as_entity().bounding_box()),
        };
        if is_default_box(&bb) {
            continue;
        }
        include(&mut out, bb.min - base);
        include(&mut out, bb.max - base);
    }
    blocks.insert(name.to_string(), out);
    out
}

/// The all-zero box is `bounding_box()`'s default for entities that do not
/// measure themselves: it says nothing about where they are.
fn is_default_box(bb: &document::types::BoundingBox3D) -> bool {
    bb.min == document::types::Vector3::ZERO && bb.max == document::types::Vector3::ZERO
}

fn include(out: &mut Option<document::types::BoundingBox3D>, point: document::types::Vector3) {
    if !(point.x.is_finite() && point.y.is_finite() && point.z.is_finite()) {
        return;
    }
    match out {
        Some(bb) => bb.expand_to_include(point),
        None => *out = Some(document::types::BoundingBox3D::from_point(point)),
    }
}

fn box_corners(bb: &document::types::BoundingBox3D) -> [document::types::Vector3; 8] {
    let (a, b) = (bb.min, bb.max);
    let v = document::types::Vector3::new;
    [
        v(a.x, a.y, a.z),
        v(b.x, a.y, a.z),
        v(a.x, b.y, a.z),
        v(b.x, b.y, a.z),
        v(a.x, a.y, b.z),
        v(b.x, a.y, b.z),
        v(a.x, b.y, b.z),
        v(b.x, b.y, b.z),
    ]
}

/// Box of an object drawn from ACIS modeler data (3DSOLID, SURFACE), measured on
/// its B-rep. Their `bounding_box()` is the all-zero default, so without this a
/// solid, or a block holding solids, has no extents: zoom, measure and capture
/// framing lose it. The B-rep is read once per distinct modeler data (cached by
/// a hash of the data), since reading it is far dearer than a box lookup.
pub fn acis_entity_bounds(e: &document::EntityType) -> Option<document::types::BoundingBox3D> {
    let acis = match e {
        document::EntityType::Solid3D(solid) => &solid.acis_data,
        document::EntityType::Surface(surface) => &surface.acis_data,
        _ => return None,
    };
    let (min, max) = cached_acis_box(acis)?;
    let mut bb = document::types::BoundingBox3D::from_point(document::types::Vector3::new(
        min[0], min[1], min[2],
    ));
    bb.expand_to_include(document::types::Vector3::new(max[0], max[1], max[2]));
    Some(bb)
}

type AcisBox = ([f64; 3], [f64; 3]);

/// Distinct modeler data whose box is kept; the table is emptied when it fills.
const ACIS_BOX_CAPACITY: usize = 4096;

fn acis_box_cache() -> &'static std::sync::Mutex<rustc_hash::FxHashMap<u64, Option<AcisBox>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<rustc_hash::FxHashMap<u64, Option<AcisBox>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn acis_key(acis: &document::entities::AcisData) -> u64 {
    crate::entities::solid3d::acis_data_key(acis)
}

/// Modeler data whose mesh is still being built off the UI thread: until it is,
/// its extents are the quick vertex box, so nothing waits for its lift.
fn deferred_acis() -> &'static std::sync::Mutex<rustc_hash::FxHashSet<u64>> {
    static DEFERRED: std::sync::OnceLock<std::sync::Mutex<rustc_hash::FxHashSet<u64>>> =
        std::sync::OnceLock::new();
    DEFERRED.get_or_init(Default::default)
}

/// Mark modeler data whose mesh is built later, off the UI thread: its extents
/// stand on its vertices until [`remember_acis_box`] records the mesh's box.
pub fn defer_acis_box(acis: &document::entities::AcisData) {
    if acis.sat_data.is_empty() && acis.sab_data.is_empty() {
        return;
    }
    deferred_acis()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(acis_key(acis));
}

fn store_acis_box(key: u64, value: Option<AcisBox>) {
    // A poisoned lock only means another thread panicked mid-insert; the map
    // itself is still a valid cache.
    let mut map = acis_box_cache().lock().unwrap_or_else(|p| p.into_inner());
    if map.len() >= ACIS_BOX_CAPACITY {
        map.clear();
    }
    map.insert(key, value);
}

/// Record the box of modeler data measured elsewhere, from the mesh the open
/// built for it: the extents then need no B-rep read of their own.
pub fn remember_acis_box(acis: &document::entities::AcisData, min: [f64; 3], max: [f64; 3]) {
    if acis.sat_data.is_empty() && acis.sab_data.is_empty() {
        return;
    }
    let key = acis_key(acis);
    deferred_acis()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
    if min.iter().chain(&max).all(|v| v.is_finite()) && (0..3).all(|k| min[k] <= max[k]) {
        store_acis_box(key, Some((min, max)));
    }
}

fn cached_acis_box(acis: &document::entities::AcisData) -> Option<AcisBox> {
    if acis.sat_data.is_empty() && acis.sab_data.is_empty() {
        return None;
    }
    let key = acis_key(acis);
    if let Some(known) = acis_box_cache().lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return *known;
    }
    if deferred_acis()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&key)
    {
        // Its mesh is on its way: the vertex box stands in, kept out of the cache.
        return crate::entities::solid3d::rough_acis_box(acis);
    }
    let measured = crate::entities::solid3d::acis_record(acis)
        .and_then(|body| ocs_solid::model::aabb(&body))
        .filter(|bb| bb.min.iter().chain(&bb.max).all(|v| v.is_finite()))
        .map(|bb| (bb.min, bb.max));
    store_acis_box(key, measured);
    measured
}

pub fn entity_bounds(e: &document::EntityType) -> ([f64; 3], [f64; 3]) {
    if let Some(bb) = acis_entity_bounds(e) {
        return ([bb.min.x, bb.min.y, bb.min.z], [bb.max.x, bb.max.y, bb.max.z]);
    }
    if let document::EntityType::Region(region) = e {
        if region.wires.is_empty() {
            if let Some(bounds) = crate::entities::solid3d::region_record(region)
                .and_then(|body| ocs_solid::model::aabb(&body))
            {
                return (bounds.min, bounds.max);
            }
        }
    }
    if let document::EntityType::Line(line) = e {
        if let Some(association) =
            document::entities::CenterMarkAssociation::read(&line.common.extended_data)
        {
            return crate::entities::centermark::mark_bounds(&association);
        }
    }
    if let document::EntityType::Solid(solid) = e {
        if let Some(bounds) = crate::entities::solid::wcs_bounds(solid) {
            return (bounds.min, bounds.max);
        }
    }
    if let document::EntityType::Spline(spline) = e {
        if let Some(bounds) = crate::entities::spline::fit_geometry_bounds(spline) {
            return (bounds.min, bounds.max);
        }
    }
    if let document::EntityType::Ellipse(ellipse) = e {
        if let Some(bounds) = ellipse_bounds(ellipse) {
            return bounds;
        }
    }
    let bounds = e.as_entity().bounding_box();
    (
        [bounds.min.x, bounds.min.y, bounds.min.z],
        [bounds.max.x, bounds.max.y, bounds.max.z],
    )
}

/// Tight WCS box of an ellipse or elliptical arc: the swept endpoints plus
/// every axis-extreme parameter inside the sweep. The generic
/// `bounding_box()` uses the major radius on both axes.
pub fn ellipse_bounds(el: &document::entities::Ellipse) -> Option<([f64; 3], [f64; 3])> {
    let (c, a, n) = (el.center, el.major_axis, el.normal);
    let r = el.minor_axis_ratio;
    // A stored normal need not be unit length; the minor axis must be.
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    if !(len > 0.0) {
        return None;
    }
    let n = document::types::Vector3::new(n.x / len, n.y / len, n.z / len);
    // Minor axis = normal x major, scaled by the ratio.
    let b = [
        (n.y * a.z - n.z * a.y) * r,
        (n.z * a.x - n.x * a.z) * r,
        (n.x * a.y - n.y * a.x) * r,
    ];
    let a = [a.x, a.y, a.z];
    if !(a.iter().chain(b.iter()).all(|v| v.is_finite())) || a == [0.0; 3] {
        return None;
    }
    let tau = std::f64::consts::TAU;
    let start = el.start_parameter;
    let mut sweep = (el.end_parameter - start).rem_euclid(tau);
    if sweep <= 1e-12 {
        sweep = tau;
    }
    let mut params = vec![start, start + sweep];
    for k in 0..3 {
        // d/dt (a cos t + b sin t) = 0  ->  t = atan2(b, a) (+ pi)
        let t0 = b[k].atan2(a[k]);
        for t in [t0, t0 + std::f64::consts::PI] {
            let off = (t - start).rem_euclid(tau);
            if off <= sweep {
                params.push(start + off);
            }
        }
    }
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let cc = [c.x, c.y, c.z];
    for t in params {
        let (ct, st) = (t.cos(), t.sin());
        for k in 0..3 {
            let v = cc[k] + a[k] * ct + b[k] * st;
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Some((min, max))
}

/// [`entity_bounds`] with the document, for entities whose extent is not
/// stored on the entity: an underlay spans its page (or its clip), and a block
/// reference spans what its definition draws once the reference transform is
/// applied to it.
pub fn entity_bounds_in(
    document: &document::Document,
    e: &document::EntityType,
) -> ([f64; 3], [f64; 3]) {
    if let document::EntityType::Underlay(underlay) = e {
        if let Some(bounds) = crate::entities::underlay::world_bounds(underlay, document) {
            return bounds;
        }
    }
    if let document::EntityType::Insert(insert) = e {
        if let Some(bounds) = crate::entities::bounds::insert_world_bounds(document, insert) {
            return (
                [bounds.min.x, bounds.min.y, bounds.min.z],
                [bounds.max.x, bounds.max.y, bounds.max.z],
            );
        }
    }
    if let document::EntityType::MultiLeader(ml) = e {
        // The stored box ends at the landing; the text is laid out (#5330).
        let (mut min, mut max) = entity_bounds(e);
        if let Some(drawn) = crate::entities::multileader::to_render(ml, document) {
            let lines = match &drawn.object {
                crate::display::render_entity::RenderObject::Lines(points) => points.as_slice(),
                _ => &[],
            };
            for p in lines.iter().chain(&drawn.fill_tris) {
                if p.iter().all(|v| v.is_finite()) {
                    for k in 0..3 {
                        min[k] = min[k].min(p[k]);
                        max[k] = max[k].max(p[k]);
                    }
                }
            }
        }
        return (min, max);
    }
    entity_bounds(e)
}

/// [`entity_aabb`] with the document (see [`entity_bounds_in`]).
pub fn entity_aabb_in(document: &document::Document, e: &document::EntityType) -> [f32; 4] {
    if let document::EntityType::Underlay(underlay) = e {
        if let Some((min, max)) = crate::entities::underlay::world_bounds(underlay, document) {
            return [min[0] as f32, min[1] as f32, max[0] as f32, max[1] as f32];
        }
    }
    entity_aabb(e)
}

pub fn entity_aabb(e: &document::EntityType) -> [f32; 4] {
    let (min, max) = entity_bounds(e);
    let min_x = min[0] as f32;
    let min_y = min[1] as f32;
    let max_x = max[0] as f32;
    let max_y = max[1] as f32;
    // The all-zero box is bounding_box()'s Default — returned by entities with
    // no usable box (unimplemented) — so treat it as UNBOUNDED (never
    // pre-rejected). A genuinely zero-size box *away* from the origin (e.g. a
    // POINT) is a valid, cullable position: keep it, otherwise point-heavy
    // drawings fill the always-checked set and stall hit-testing.
    if min_x == 0.0 && min_y == 0.0 && max_x == 0.0 && max_y == 0.0 {
        return WireModel::UNBOUNDED_AABB;
    }
    [min_x, min_y, max_x, max_y]
}

pub fn civil_drawn_cache(blob: &[u8]) -> bool {
    // An 8-byte header, then records of `u32 size, u32 type, payload`.
    blob.get(12..16).is_some_and(|t| u32::from_le_bytes([t[0], t[1], t[2], t[3]]) != 36)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed box from `lo` to `hi` as a 3DSOLID.
    fn box_solid(lo: [f64; 3], hi: [f64; 3]) -> document::EntityType {
        let v = |x: f64, y: f64, z: f64| [x, y, z];
        let vertices = [
            v(lo[0], lo[1], lo[2]),
            v(hi[0], lo[1], lo[2]),
            v(hi[0], hi[1], lo[2]),
            v(lo[0], hi[1], lo[2]),
            v(lo[0], lo[1], hi[2]),
            v(hi[0], lo[1], hi[2]),
            v(hi[0], hi[1], hi[2]),
            v(lo[0], hi[1], hi[2]),
        ];
        let faces = [
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![0, 4, 7, 3],
            vec![1, 2, 6, 5],
        ];
        let body = ocs_solid::model::faceted_solid(&vertices, &faces).expect("box solid");
        crate::entities::acis_import::painted_body_entity(&body, None, &[], false).expect("box entity")
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// A 3DSOLID measures itself on its B-rep, not as the all-zero default box.
    #[test]
    fn solid_bounds_come_from_its_brep() {
        let solid = box_solid([10.0, 20.0, 30.0], [40.0, 60.0, 90.0]);
        assert!(matches!(solid, document::EntityType::Solid3D(_)));
        let (min, max) = entity_bounds(&solid);
        assert!(close(min, [10.0, 20.0, 30.0]), "{min:?}");
        assert!(close(max, [40.0, 60.0, 90.0]), "{max:?}");
        // The second read comes from the cache and agrees.
        assert_eq!(entity_bounds(&solid), (min, max));
    }

    /// A box remembered from the open's mesh answers for the solid: no B-rep is
    /// read for its extents.
    #[test]
    fn a_remembered_box_answers_for_the_solid() {
        let solid = box_solid([7.0, 8.0, 9.0], [17.0, 18.0, 19.0]);
        let document::EntityType::Solid3D(record) = &solid else {
            panic!("a 3DSOLID")
        };
        remember_acis_box(&record.acis_data, [7.0, 8.0, 9.0], [17.5, 18.0, 19.0]);
        let (min, max) = entity_bounds(&solid);
        assert!(close(min, [7.0, 8.0, 9.0]), "{min:?}");
        // The remembered box, not one measured again on the B-rep.
        assert!(close(max, [17.5, 18.0, 19.0]), "{max:?}");
    }

    /// The same modeler data is lifted once: every later ask shares that lift.
    #[test]
    fn the_same_modeler_data_is_lifted_once() {
        let solid = box_solid([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]);
        let document::EntityType::Solid3D(record) = &solid else {
            panic!("a 3DSOLID")
        };
        let first = crate::entities::solid3d::lifted_acis(&record.acis_data, None).expect("lifted");
        let again = crate::entities::solid3d::lifted_acis(&record.acis_data, None).expect("lifted");
        assert!(std::sync::Arc::ptr_eq(&first, &again));
        assert_eq!(first.0.len(), 1);
        assert!(first.1.is_empty());
    }

    /// A block holding only a solid has extents, carried by its reference (as a
    /// STEP import builds them: one block per part, inserted at the origin).
    #[test]
    fn block_of_a_solid_is_measured_through_its_reference() {
        let mut doc = document::Document::new();
        let solid = box_solid([0.0, 0.0, 0.0], [100.0, 50.0, 25.0]);
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "PART",
            document::types::Vector3::ZERO,
            &[solid],
        );
        let definition = block_definition_bounds(&doc, "PART").expect("block bounds");
        assert!(close([definition.max.x, definition.max.y, definition.max.z], [100.0, 50.0, 25.0]));
        let insert = document::entities::Insert::new("PART", document::types::Vector3::new(1000.0, 0.0, 0.0));
        let world = insert_world_bounds(&doc, &insert).expect("insert bounds");
        assert!(close([world.min.x, world.min.y, world.min.z], [1000.0, 0.0, 0.0]));
        assert!(close([world.max.x, world.max.y, world.max.z], [1100.0, 50.0, 25.0]));
    }
}
