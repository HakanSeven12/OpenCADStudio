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
    lower_left(doc, handles, None)
}

/// [`entities_lower_left_by_bbox`] with the box along the axes of `ucs`: the
/// corner (in WCS) that looks lower left to someone working in that UCS.
pub fn entities_lower_left_in_ucs(
    doc: &document::Document,
    handles: &[document::Handle],
    ucs: &crate::entities::ucs_xform::UcsXform,
) -> glam::DVec3 {
    let world = crate::entities::ucs_xform::UcsXform::identity();
    let Some((axis, angle_rad)) = ucs.turn_to(&world) else {
        return entities_lower_left_by_bbox(doc, handles);
    };
    let turn = crate::entities::transform::EntityTransform::Rotate { center: glam::DVec3::ZERO, axis, angle_rad };
    ucs.vec_to_wcs(lower_left(doc, handles, Some(&turn)))
}

fn lower_left(
    doc: &document::Document,
    handles: &[document::Handle],
    turn: Option<&crate::entities::transform::EntityTransform>,
) -> glam::DVec3 {
    let mut blocks = rustc_hash::FxHashMap::default();
    let mut min = glam::DVec3::splat(f64::INFINITY);
    let mut any = false;
    for &h in handles {
        let Some(e) = doc.get_entity(h) else { continue };
        let turned = turn.map(|turn| {
            let mut e = e.clone();
            crate::entities::dispatch::apply_transform(&mut e, turn);
            e
        });
        let e = turned.as_ref().unwrap_or(e);
        let bb = match e {
            document::EntityType::Insert(insert) => insert_bounds(doc, insert, &mut blocks, 0)
                .unwrap_or_else(|| e.as_entity().bounding_box()),
            _ => {
                let (lo, hi) = entity_bounds_in(doc, e);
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
                let (lo, hi) = entity_bounds_in(doc, entity);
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
        use crate::entities::traits::RenderConvertible;
        let bb = attribute
            .to_render(doc)
            .and_then(|drawn| drawn_text_bounds(&drawn))
            .unwrap_or_else(|| document::Entity::bounding_box(attribute));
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

/// World box of the lines and points alone of a single block reference: never
/// outside [`insert_world_bounds`], and quick, as no text is laid out.
pub fn insert_line_bounds(
    doc: &document::Document,
    insert: &document::entities::Insert,
) -> Option<document::types::BoundingBox3D> {
    let base = crate::entities::block_ref::block_base_point(doc, &insert.block_name);
    let mut local = None;
    for &handle in &doc.block_records.get(&insert.block_name)?.entity_handles {
        let Some(e @ (document::EntityType::Line(_) | document::EntityType::Point(_))) =
            doc.get_entity(handle)
        else {
            continue;
        };
        let (lo, hi) = entity_bounds(e);
        let bb = document::types::BoundingBox3D::new(
            document::types::Vector3::new(lo[0], lo[1], lo[2]),
            document::types::Vector3::new(hi[0], hi[1], hi[2]),
        );
        if !is_default_box(&bb) {
            include(&mut local, bb.min - base);
            include(&mut local, bb.max - base);
        }
    }
    let transform = insert.get_transform();
    let mut out = None;
    for corner in box_corners(&local?) {
        include(&mut out, transform.apply(corner));
    }
    out
}

/// Box of the named block definition's contents, relative to its base point.
pub fn block_definition_bounds(
    doc: &document::Document,
    name: &str,
) -> Option<document::types::BoundingBox3D> {
    block_bounds(doc, name, &mut BlockBounds::default(), 0)
}

/// Box of what a table cell shows of the named block, in the block's own
/// coordinates: its contents and the places of its attributes.
pub fn cell_block_bounds(
    doc: &document::Document,
    name: &str,
) -> Option<document::types::BoundingBox3D> {
    let base = crate::entities::block_ref::block_base_point(doc, name);
    let mut out = None;
    if let Some(bb) = block_definition_bounds(doc, name) {
        include(&mut out, bb.min + base);
        include(&mut out, bb.max + base);
    }
    for &handle in &doc.block_records.get(name)?.entity_handles {
        if let Some(e @ document::EntityType::AttributeDefinition(_)) = doc.get_entity(handle) {
            let bb = e.as_entity().bounding_box();
            include(&mut out, bb.min);
            include(&mut out, bb.max);
        }
    }
    out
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
            _ => {
                let (lo, hi) = entity_bounds_in(doc, e);
                document::types::BoundingBox3D::new(
                    document::types::Vector3::new(lo[0], lo[1], lo[2]),
                    document::types::Vector3::new(hi[0], hi[1], hi[2]),
                )
            }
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
    if let document::EntityType::Hatch(hatch) = e {
        if let Some(bounds) = hatch_bounds(hatch) {
            return bounds;
        }
    }
    let bounds = e.as_entity().bounding_box();
    let mut min = [bounds.min.x, bounds.min.y, bounds.min.z];
    let mut max = [bounds.max.x, bounds.max.y, bounds.max.z];
    match e {
        document::EntityType::LwPolyline(pl) => widen_by_segments(
            &mut min,
            &mut max,
            pl.vertices.iter().map(|v| {
                let widths =
                    crate::entities::lwpolyline::vertex_segment_widths(v, pl.constant_width);
                ([v.location.x, v.location.y], v.bulge, widths)
            }),
            pl.is_closed,
            pl.elevation,
            pl.normal,
        ),
        document::EntityType::Polyline2D(pl) => widen_by_segments(
            &mut min,
            &mut max,
            pl.vertices.iter().map(|v| {
                let widths = crate::entities::polyline::polyline2d_vertex_segment_widths(
                    v,
                    pl.start_width,
                    pl.end_width,
                );
                ([v.location.x, v.location.y], v.bulge, widths)
            }),
            pl.is_closed(),
            pl.elevation,
            pl.normal,
        ),
        _ => {}
    }
    (min, max)
}

/// Widen the box of a planar polyline's vertices by what lies between them:
/// the arc segments and the band a width paints. `segments` gives each
/// vertex's place, bulge and start and end width, in the polyline's own plane.
fn widen_by_segments(
    min: &mut [f64; 3],
    max: &mut [f64; 3],
    segments: impl Iterator<Item = ([f64; 2], f64, (f64, f64))> + Clone,
    closed: bool,
    elevation: f64,
    normal: document::types::Vector3,
) {
    let straight = |(_, bulge, (start, end)): ([f64; 2], f64, (f64, f64))| {
        bulge == 0.0 && start <= 0.0 && end <= 0.0
    };
    if segments.clone().all(straight) {
        return;
    }
    let normal = (normal.x, normal.y, normal.z);
    let (ax, ay) = crate::entities::transform::ocs_axes(normal);
    let (ax, ay) = ([ax.0, ax.1, ax.2], [ay.0, ay.1, ay.2]);
    let mut add = |x: f64, y: f64| {
        let p = crate::entities::transform::ocs_point_to_wcs((x, y, elevation), normal);
        for (k, v) in [p.0, p.1, p.2].into_iter().enumerate() {
            if v.is_finite() {
                min[k] = min[k].min(v);
                max[k] = max[k].max(v);
            }
        }
    };
    let next = segments.clone().skip(1).chain(segments.clone().take(closed as usize));
    for ((p0, bulge, widths), (p1, ..)) in segments.zip(next) {
        let (half0, half1) = (widths.0.max(0.0) * 0.5, widths.1.max(0.0) * 0.5);
        let Some(arc) = crate::entities::common::BulgeArc::from_bulge(p0, p1, bulge) else {
            let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
            let length = dx.hypot(dy);
            if length > 0.0 {
                let side = [-dy / length, dx / length];
                for (p, half) in [(p0, half0), (p1, half1)] {
                    add(p[0] + side[0] * half, p[1] + side[1] * half);
                    add(p[0] - side[0] * half, p[1] - side[1] * half);
                }
            }
            continue;
        };
        // The band at `along` (0..1) of the arc, on both of its edges.
        let mut across = |along: f64| {
            let (sin, cos) = (arc.start_angle + arc.sweep * along).sin_cos();
            let half = half0 + (half1 - half0) * along;
            for radius in [arc.radius + half, arc.radius - half] {
                add(arc.center[0] + radius * cos, arc.center[1] + radius * sin);
            }
        };
        across(0.0);
        across(1.0);
        for k in 0..3 {
            // The arc runs furthest along a world axis where its radius points
            // that way in the polyline's plane.
            let furthest = ay[k].atan2(ax[k]);
            for angle in [furthest, furthest + std::f64::consts::PI] {
                let along = ((angle - arc.start_angle) * arc.sweep.signum())
                    .rem_euclid(std::f64::consts::TAU)
                    / arc.sweep.abs();
                if along <= 1.0 {
                    across(along);
                }
            }
        }
    }
}

/// The box of a hatch's boundary: its arcs reach as far as they go, whether
/// the path keeps them as edges or as bulges between vertices. `None` for a
/// hatch without a boundary.
fn hatch_bounds(hatch: &document::entities::Hatch) -> Option<([f64; 3], [f64; 3])> {
    use document::entities::BoundaryEdge;
    let normal = (hatch.normal.x, hatch.normal.y, hatch.normal.z);
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let straight = (0.0, 0.0);
    for edge in hatch.paths.iter().flat_map(|path| &path.edges) {
        let mut closed = false;
        let run: Vec<([f64; 2], f64)> = match edge {
            BoundaryEdge::Line(line) => {
                vec![([line.start.x, line.start.y], 0.0), ([line.end.x, line.end.y], 0.0)]
            }
            BoundaryEdge::Polyline(outline) => {
                closed = outline.is_closed;
                outline.vertices.iter().map(|v| ([v.x, v.y], v.z)).collect()
            }
            BoundaryEdge::CircularArc(arc) => {
                let tau = std::f64::consts::TAU;
                // A clockwise edge keeps its angles mirrored.
                let start = if arc.counter_clockwise { arc.start_angle } else { -arc.end_angle };
                let mut sweep = (arc.end_angle - arc.start_angle).rem_euclid(tau);
                if sweep <= 1e-12 {
                    sweep = tau;
                }
                let bulge = (sweep / 8.0).tan();
                (0..3)
                    .map(|k| {
                        let (sin, cos) = (start + sweep * 0.5 * k as f64).sin_cos();
                        let at = [arc.center.x + arc.radius * cos, arc.center.y + arc.radius * sin];
                        (at, bulge)
                    })
                    .collect()
            }
            BoundaryEdge::EllipticArc(arc) => {
                let mut ellipse = document::entities::Ellipse {
                    center: document::types::Vector3::new(arc.center.x, arc.center.y, 0.0),
                    ..Default::default()
                };
                let major = arc.major_axis_endpoint;
                ellipse.major_axis = document::types::Vector3::new(major.x, major.y, 0.0);
                ellipse.minor_axis_ratio = arc.minor_axis_ratio;
                (ellipse.start_parameter, ellipse.end_parameter) = if arc.counter_clockwise {
                    (arc.start_angle, arc.end_angle)
                } else {
                    (-arc.end_angle, -arc.start_angle)
                };
                let Some((lo, hi)) = ellipse_bounds(&ellipse) else {
                    continue;
                };
                [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]]
                    .map(|corner| (corner, 0.0))
                    .to_vec()
            }
            BoundaryEdge::Spline(spline) => {
                let points = if spline.control_points.is_empty() {
                    spline.fit_points.iter().map(|p| ([p.x, p.y], 0.0)).collect()
                } else {
                    spline.control_points.iter().map(|p| ([p.x, p.y], 0.0)).collect()
                };
                points
            }
        };
        for ([x, y], _) in &run {
            let p = crate::entities::transform::ocs_point_to_wcs((*x, *y, hatch.elevation), normal);
            for (k, v) in [p.0, p.1, p.2].into_iter().enumerate() {
                if v.is_finite() {
                    min[k] = min[k].min(v);
                    max[k] = max[k].max(v);
                }
            }
        }
        widen_by_segments(
            &mut min,
            &mut max,
            run.iter().map(|&(at, bulge)| (at, bulge, straight)),
            closed,
            hatch.elevation,
            hatch.normal,
        );
    }
    min.iter().chain(&max).all(|v| v.is_finite()).then_some((min, max))
}

/// The box of the characters a text object draws, turned, justified and
/// wrapped as they are. `None` when it draws none.
fn drawn_text_bounds(
    drawn: &crate::display::render_entity::RenderEntity,
) -> Option<document::types::BoundingBox3D> {
    let crate::display::render_entity::RenderObject::Text(runs) = &drawn.object else {
        return None;
    };
    let mut out = None;
    // Runs in the drawing's XY plane are drawn at the insertion's height.
    let z = drawn.snap_pts.first().map_or(0.0, |(at, _)| at.z);
    for run in runs {
        let (strokes, fill_tris) = run.outlines();
        for &[x, y] in strokes.iter().flatten().chain(&fill_tris) {
            let (x, y) = (x as f64, y as f64);
            let [x, y, z] = match &run.plane {
                Some(plane) => [0, 1, 2]
                    .map(|k| plane.origin[k] + plane.x_axis[k] * x + plane.y_axis[k] * y),
                None => [run.origin[0] + x, run.origin[1] + y, z],
            };
            if x.is_finite() && y.is_finite() && z.is_finite() {
                include(&mut out, document::types::Vector3::new(x, y, z));
            }
        }
    }
    out
}

/// Tight WCS box of an ellipse or elliptical arc: the swept endpoints plus
/// every axis-extreme parameter inside the sweep. The generic
/// `bounding_box()` uses the major radius on both axes.
pub fn ellipse_bounds(el: &document::entities::Ellipse) -> Option<([f64; 3], [f64; 3])> {
    let (c, a, n) = (el.center, el.major_axis, el.normal);
    let r = el.minor_axis_ratio;
    // A stored normal need not be unit length; the minor axis must be.
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    if len.is_nan() || len <= 0.0 {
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

/// Tight glyph-accurate world bounding box of a text-bearing entity (`Text`,
/// `MText`, `AttributeEntity`, `AttributeDefinition`), measured from the
/// strokes and fills its font layout draws. Returns `None` when the entity is
/// not text-bearing or draws no glyphs.
pub fn text_entity_bounds(
    document: &document::Document,
    e: &document::EntityType,
) -> Option<([f64; 3], [f64; 3])> {
    use crate::entities::traits::RenderConvertible;
    let drawn = match e {
        document::EntityType::Text(text) => text.to_render(document),
        document::EntityType::MText(text) => text.to_render(document),
        document::EntityType::AttributeDefinition(text) => text.to_render(document),
        document::EntityType::AttributeEntity(text) => text.to_render(document),
        _ => None,
    };
    let bounds = drawn.as_ref().and_then(drawn_text_bounds)?;
    Some((
        [bounds.min.x, bounds.min.y, bounds.min.z],
        [bounds.max.x, bounds.max.y, bounds.max.z],
    ))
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
    if let Some(bounds) = arch_bounds(document, e) {
        return bounds;
    }
    if let document::EntityType::Insert(insert) = e {
        if let Some(bounds) = crate::entities::bounds::insert_world_bounds(document, insert) {
            return (
                [bounds.min.x, bounds.min.y, bounds.min.z],
                [bounds.max.x, bounds.max.y, bounds.max.z],
            );
        }
    }
    // Text is measured on the characters it draws: the object stores where it
    // starts, not how far its font, justification and wrapping take it.
    if let Some(bounds) = text_entity_bounds(document, e) {
        return bounds;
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
    if let Some(bounds) = drawn_object_bounds(document, e) {
        return bounds;
    }
    entity_bounds(e)
}

/// The box of an application object whose record states none: a surface by
/// its triangles, whatever its style shows of them, any other object by what
/// it draws.
fn drawn_object_bounds(
    document: &document::Document,
    e: &document::EntityType,
) -> Option<([f64; 3], [f64; 3])> {
    let (own_min, own_max) = match e {
        document::EntityType::Extended(_) | document::EntityType::Unknown(_) => entity_bounds(e),
        _ => return None,
    };
    if own_min != [0.0; 3] || own_max != [0.0; 3] {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut add = |p: [f64; 3]| {
        // A break between two runs of a line.
        if p.iter().all(|v| v.is_finite()) {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
    };
    let civil = match e {
        document::EntityType::Extended(entity) => match &entity.data {
            document::entities::ExtendedEntityData::Civil(data) => Some(data),
            _ => None,
        },
        _ => None,
    };
    if let Some(tin) = civil.and_then(crate::entities::civil::surface_tin) {
        tin.visible_triangles().flatten().for_each(|p| add([p.x, p.y, p.z]));
    } else {
        let cache = e.common().graphic_data.as_deref();
        let drawn = match (civil, cache) {
            (_, Some(cache)) if civil.is_none_or(|data| civil_drawn_cache(cache) && !crate::entities::civil::drawn_over_picture(data)) => {
                crate::entities::proxy_graphics::decode(cache)
            }
            (Some(data), _) => {
                crate::entities::civil::decoded(data, e.common().handle.value(), document)?
            }
            _ => return None,
        };
        drawn.polylines.iter().for_each(|line| line.points.iter().copied().for_each(&mut add));
        drawn.fills.iter().for_each(|fill| fill.tris.iter().copied().for_each(&mut add));
        drawn.texts.iter().for_each(|text| add(text.position));
        drawn.markers.iter().for_each(|marker| add(marker.at));
    }
    (min[0] <= max[0]).then_some((min, max))
}

/// [`entity_aabb`] with the document (see [`entity_bounds_in`]).
pub fn entity_aabb_in(document: &document::Document, e: &document::EntityType) -> [f32; 4] {
    if let document::EntityType::Underlay(underlay) = e {
        if let Some((min, max)) = crate::entities::underlay::world_bounds(underlay, document) {
            return [min[0] as f32, min[1] as f32, max[0] as f32, max[1] as f32];
        }
    }
    if let Some((min, max)) = arch_bounds(document, e) {
        return [min[0] as f32, min[1] as f32, max[0] as f32, max[1] as f32];
    }
    entity_aabb(e)
}

/// The box of an architectural object drawn from its record: a door's open
/// leaf reaches past the box its preview shows.
fn arch_bounds(document: &document::Document, e: &document::EntityType) -> Option<([f64; 3], [f64; 3])> {
    if !matches!(e, document::EntityType::Extended(_)) {
        return None;
    }
    let blocks = crate::entities::arch::shown_blocks(e, document);
    if !blocks.is_empty() {
        let bounds = blocks.iter().filter_map(|insert| insert_world_bounds(document, insert));
        let bounds = bounds.map(|b| ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]));
        return bounds.reduce(|a, b| (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k]))));
    }
    let drawn = crate::entities::arch::decoded(e, document)?;
    let mut points = drawn.polylines.iter().flat_map(|line| line.points.iter());
    let first = *points.next()?;
    Some(points.fold((first, first), |(min, max), p| {
        (std::array::from_fn(|k| min[k].min(p[k])), std::array::from_fn(|k| max[k].max(p[k])))
    }))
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

    fn polyline(points: &[(f64, f64, f64)], closed: bool) -> document::entities::LwPolyline {
        let mut pl = document::entities::LwPolyline::new();
        for &(x, y, bulge) in points {
            pl.add_point_with_bulge(document::types::Vector2::new(x, y), bulge);
        }
        pl.is_closed = closed;
        pl
    }

    fn assert_box(e: document::EntityType, lo: [f64; 3], hi: [f64; 3]) {
        let (min, max) = entity_bounds(&e);
        assert!(close(min, lo) && close(max, hi), "{min:?} {max:?}");
    }

    /// The box of a polyline reaches round its arc segments, on the side the
    /// bulge turns to, and no further than the arc goes.
    #[test]
    fn polyline_bounds_reach_round_its_arcs() {
        let half = polyline(&[(0.0, 0.0, 1.0), (0.0, 10.0, 0.0)], false);
        assert_box(document::EntityType::LwPolyline(half), [0.0, 0.0, 0.0], [5.0, 10.0, 0.0]);
        let other = polyline(&[(0.0, 0.0, -1.0), (0.0, 10.0, 0.0)], false);
        assert_box(document::EntityType::LwPolyline(other), [-5.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
        // A quarter turn stays inside its corner.
        let quarter = (std::f64::consts::FRAC_PI_8).tan();
        let corner = polyline(&[(10.0, 0.0, quarter), (0.0, 10.0, 0.0)], false);
        assert_box(document::EntityType::LwPolyline(corner), [0.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
        // The arc that closes the outline counts.
        let round = polyline(&[(-5.0, 0.0, 1.0), (5.0, 0.0, 1.0)], true);
        assert_box(document::EntityType::LwPolyline(round), [-5.0, -5.0, 0.0], [5.0, 5.0, 0.0]);
    }

    /// A polyline stood on its edge bulges upwards, and one seen from behind
    /// bulges to the other side.
    #[test]
    fn polyline_arcs_are_measured_in_their_own_plane() {
        let mut wall = polyline(&[(0.0, 0.0, -1.0), (10.0, 0.0, 0.0)], false);
        wall.normal = document::types::Vector3::new(0.0, -1.0, 0.0);
        wall.elevation = 3.0;
        assert_box(document::EntityType::LwPolyline(wall), [0.0, -3.0, 0.0], [10.0, -3.0, 5.0]);
        let mut behind = polyline(&[(0.0, 0.0, 1.0), (0.0, 10.0, 0.0)], false);
        behind.normal = document::types::Vector3::new(0.0, 0.0, -1.0);
        assert_box(document::EntityType::LwPolyline(behind), [-5.0, 0.0, 0.0], [0.0, 10.0, 0.0]);
    }

    /// The band of a wide polyline counts: a ring made of two wide half
    /// circles measures its outer edge.
    #[test]
    fn polyline_bounds_take_in_the_width() {
        let mut ring = polyline(&[(-3.75, 0.0, 1.0), (3.75, 0.0, 1.0)], true);
        ring.constant_width = 2.5;
        assert_box(document::EntityType::LwPolyline(ring), [-5.0, -5.0, 0.0], [5.0, 5.0, 0.0]);
        let mut arrow = polyline(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0)], false);
        arrow.vertices[0].start_width = 4.0;
        assert_box(document::EntityType::LwPolyline(arrow), [0.0, -2.0, 0.0], [10.0, 2.0, 0.0]);
        let mut old = document::entities::Polyline2D::new();
        for x in [0.0, 10.0] {
            let at = document::types::Vector3::new(x, 0.0, 0.0);
            old.vertices.push(document::entities::Vertex2D::new(at));
        }
        old.vertices[0].bulge = 1.0;
        let old = document::EntityType::Polyline2D(Box::new(old));
        assert_box(old, [0.0, -5.0, 0.0], [10.0, 0.0, 0.0]);
    }

    /// A round hatch spans its circle, kept as bulges or as an arc edge, and a
    /// part of an arc no more than its part.
    #[test]
    fn hatch_bounds_reach_round_its_arcs() {
        use document::entities::{BoundaryEdge, BoundaryPath, CircularArcEdge, Hatch, PolylineEdge};
        use document::types::{Vector2, Vector3};
        let hatch = |edge: BoundaryEdge| {
            let mut path = BoundaryPath::new();
            path.edges.push(edge);
            let mut hatch = Hatch::new();
            hatch.paths.push(path);
            document::EntityType::Hatch(Box::new(hatch))
        };
        let ring = PolylineEdge {
            vertices: vec![Vector3::new(-5.0, 0.0, 1.0), Vector3::new(5.0, 0.0, 1.0)],
            is_closed: true,
        };
        assert_box(hatch(BoundaryEdge::Polyline(ring)), [-5.0, -5.0, 0.0], [5.0, 5.0, 0.0]);
        let arc = |start: f64, end: f64, counter_clockwise: bool| {
            hatch(BoundaryEdge::CircularArc(CircularArcEdge {
                center: Vector2::new(1.0, 1.0),
                radius: 2.0,
                start_angle: start,
                end_angle: end,
                counter_clockwise,
            }))
        };
        let quarter = std::f64::consts::FRAC_PI_2;
        assert_box(arc(0.0, 4.0 * quarter, true), [-1.0, -1.0, 0.0], [3.0, 3.0, 0.0]);
        assert_box(arc(0.0, quarter, true), [1.0, 1.0, 0.0], [3.0, 3.0, 0.0]);
        assert_box(arc(0.0, quarter, false), [1.0, -1.0, 0.0], [3.0, 1.0, 0.0]);
    }

    /// Text spans the characters it draws: paragraph text hangs down from its
    /// top corner, turned text turns, and centred text spreads to both sides.
    #[test]
    fn text_bounds_are_those_of_the_drawn_text() {
        use document::entities::{MText, Text, TextHorizontalAlignment};
        use document::types::Vector3;
        let doc = document::Document::new();
        let paragraph = MText {
            value: "ONE\\PTWO\\PTHREE".into(),
            insertion_point: Vector3::new(10.0, 10.0, 2.0),
            height: 1.0,
            ..MText::default()
        };
        let (min, max) = entity_bounds_in(&doc, &document::EntityType::MText(Box::new(paragraph)));
        assert!(min[1] < 7.0 && max[1] <= 10.0 + 1e-3, "{min:?} {max:?}");
        assert!(min[0] >= 10.0 - 1e-3 && max[0] > 12.0, "{min:?} {max:?}");
        assert_eq!((min[2], max[2]), (2.0, 2.0));

        let mut upright = Text::with_value("HELLO", Vector3::new(5.0, 5.0, 0.0));
        upright.height = 2.0;
        let flat = entity_bounds_in(&doc, &document::EntityType::Text(Box::new(upright.clone())));
        upright.rotation = std::f64::consts::FRAC_PI_2;
        let turned = entity_bounds_in(&doc, &document::EntityType::Text(Box::new(upright.clone())));
        let (length, height) = (flat.1[0] - 5.0, flat.1[1] - 5.0);
        assert!(length > height && height > 1.0, "{flat:?}");
        assert!((turned.1[1] - 5.0 - length).abs() < 1e-3, "{turned:?}");
        assert!((5.0 - turned.0[0] - height).abs() < 1e-3, "{turned:?}");

        upright.rotation = 0.0;
        upright.horizontal_alignment = TextHorizontalAlignment::Center;
        upright.alignment_point = Some(Vector3::new(5.0, 5.0, 0.0));
        let centred = entity_bounds_in(&doc, &document::EntityType::Text(Box::new(upright)));
        let middle = (centred.0[0] + centred.1[0]) * 0.5;
        assert!((middle - 5.0).abs() < 0.5, "{centred:?}");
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

    /// The quick box of a dimension picture never reaches outside the full one,
    /// turned, scaled and with its own base point, and leaves out the text.
    #[test]
    fn the_box_of_a_blocks_lines_lies_in_the_box_of_the_block() {
        use document::types::Vector3;
        let mut doc = document::Document::new();
        let mut text = document::entities::Text::new();
        text.value = "1234567".into();
        text.height = 5.0;
        text.insertion_point = Vector3::new(20.0, 30.0, 0.0);
        let content = [
            document::EntityType::Line(document::entities::Line::from_points(
                Vector3::new(10.0, 10.0, 0.0),
                Vector3::new(40.0, 20.0, 0.0),
            )),
            document::EntityType::Text(Box::new(text)),
        ];
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "*D1",
            Vector3::new(5.0, 5.0, 0.0),
            &content,
        );
        let insert = document::entities::Insert::new("*D1", Vector3::new(100.0, 0.0, 0.0));
        let lines = insert_line_bounds(&doc, &insert).expect("line bounds");
        assert!(close([lines.min.x, lines.min.y, lines.min.z], [105.0, 5.0, 0.0]), "{lines:?}");
        assert!(close([lines.max.x, lines.max.y, lines.max.z], [135.0, 15.0, 0.0]), "{lines:?}");

        let turned = insert.with_rotation(0.7).with_scale(2.0, 2.0, 2.0);
        let lines = insert_line_bounds(&doc, &turned).expect("line bounds");
        let all = insert_world_bounds(&doc, &turned).expect("bounds");
        assert!(all.min.x <= lines.min.x && all.min.y <= lines.min.y, "{all:?} {lines:?}");
        assert!(all.max.x >= lines.max.x && all.max.y > lines.max.y + 1.0, "{all:?} {lines:?}");
    }

    #[test]
    fn text_entity_bounds_measures_glyphs_for_text_mtext_and_attributes() {
        use document::entities::{AttributeDefinition, AttributeEntity, MText, Text};
        use document::types::Vector3;

        let doc = document::Document::new();

        // Proportional glyph widths: "WWWW" is strictly wider than "IIII" at identical height.
        let mut narrow = Text::with_value("IIII", Vector3::ZERO);
        narrow.height = 10.0;
        let mut wide = Text::with_value("WWWW", Vector3::ZERO);
        wide.height = 10.0;
        let (n_min, n_max) =
            text_entity_bounds(&doc, &document::EntityType::Text(Box::new(narrow)))
                .expect("narrow text bounds");
        let (w_min, w_max) =
            text_entity_bounds(&doc, &document::EntityType::Text(Box::new(wide)))
                .expect("wide text bounds");
        assert!(
            (w_max[0] - w_min[0]) > (n_max[0] - n_min[0]) + 1.0,
            "expected WWWW ({w_min:?}..{w_max:?}) wider than IIII ({n_min:?}..{n_max:?})"
        );

        // Empty text draws no glyphs and returns None.
        let empty = Text::with_value("", Vector3::new(50.0, 60.0, 0.0));
        assert!(
            text_entity_bounds(&doc, &document::EntityType::Text(Box::new(empty))).is_none(),
            "empty text should have no glyph extents"
        );

        // MText with two lines has greater height than a single line.
        let mut mt = MText::with_value("LINE1\\PLINE2", Vector3::new(10.0, 20.0, 0.0));
        mt.height = 5.0;
        let (m_min, m_max) =
            text_entity_bounds(&doc, &document::EntityType::MText(Box::new(mt)))
                .expect("mtext bounds");
        assert!(m_max[0] > m_min[0] && (m_max[1] - m_min[1]) > 6.0, "{m_min:?}..{m_max:?}");

        // AttributeEntity and AttributeDefinition produce tight glyph bounds.
        let attrib = AttributeEntity {
            value: "VAL".into(),
            height: 4.0,
            insertion_point: Vector3::new(5.0, 5.0, 0.0),
            ..AttributeEntity::default()
        };
        let (a_min, a_max) = text_entity_bounds(
            &doc,
            &document::EntityType::AttributeEntity(Box::new(attrib)),
        )
        .expect("attrib bounds");
        assert!(a_max[0] > a_min[0] && a_max[1] > a_min[1], "{a_min:?}..{a_max:?}");

        let attdef = AttributeDefinition {
            tag: "TAG".into(),
            height: 4.0,
            insertion_point: Vector3::new(5.0, 5.0, 0.0),
            ..AttributeDefinition::default()
        };
        let (d_min, d_max) = text_entity_bounds(
            &doc,
            &document::EntityType::AttributeDefinition(Box::new(attdef)),
        )
        .expect("attdef bounds");
        assert!(d_max[0] > d_min[0] && d_max[1] > d_min[1], "{d_min:?}..{d_max:?}");
    }
}
