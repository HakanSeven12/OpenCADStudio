//! Surfaces of a drawing: what a TIN or grid surface draws, its engine, its
//! level of detail and the grid files kept beside the drawing.

use super::*;

/// Surface style components in plan view (`SurfaceDisplayStyleType`).
pub(super) const SURFACE_TRIANGLES: usize = 1;
pub const SURFACE_BOUNDARY: usize = 2;
pub const SURFACE_MAJOR_CONTOUR: usize = 3;
pub const SURFACE_MINOR_CONTOUR: usize = 4;
/// The surface style component that shows the elevation analysis.
pub const SURFACE_ELEVATIONS: usize = 8;

/// Each elevation analysis range's part of the surface as triangles, with
/// the range's colour.
fn elevation_bands(surface: &TinSurface, ranges: &[c3d::TinElevationRange]) -> Vec<(document::types::Color, Vec<[f64; 3]>)> {
    ranges
        .iter()
        .filter_map(|range| {
            let color = range.color()?;
            let mut tris = Vec::new();
            for t in surface.visible_triangles() {
                band_part(t.map(|p| [p.x, p.y, p.z]), range.min_elevation, range.max_elevation, &mut tris);
            }
            Some((color, tris))
        })
        .collect()
}

/// An elevation analysis range with what the surface of `triangles`
/// measures in it. On an eight-range surface of Civil 3D 2027 these equal
/// the areas, extents, volumes and triangle counts it stored.
fn measured_range(triangles: &[[ocs_tin::Vector3; 3]], color_word: u32, low: f64, high: f64) -> c3d::TinElevationRange {
    use ocs_tin::analysis::clip_by_elevation;
    let mut r = c3d::TinElevationRange {
        color_word,
        min_elevation: low,
        max_elevation: high,
        area_2d: 0.0,
        area_3d: 0.0,
        extents: [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        triangles: 0,
        volume: 0.0,
    };
    // The polygon's triangles, each with its area in plan.
    let fan = |poly: &[ocs_tin::Vector3]| -> Vec<([ocs_tin::Vector3; 3], f64)> {
        (2..poly.len())
            .map(|k| {
                let (a, b, c) = (poly[0], poly[k - 1], poly[k]);
                ([a, b, c], ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0)
            })
            .collect()
    };
    for t in triangles {
        let (bottom, top) = t.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.z), h.max(p.z)));
        // What lies above the range counts in the volume by its full height.
        if top > high {
            r.volume += fan(&clip_by_elevation(t, high, f64::INFINITY)).iter().map(|(_, area)| area * (high - low)).sum::<f64>();
        }
        let level_inside = bottom == top && bottom >= low && bottom <= high;
        if !level_inside && (top <= low || bottom >= high) {
            continue;
        }
        let part = clip_by_elevation(t, low, high);
        for p in part.iter().filter(|_| part.len() >= 3) {
            let e = r.extents;
            r.extents = [e[0].min(p.x), e[1].min(p.y), e[2].max(p.x), e[3].max(p.y)];
        }
        for ([a, b, c], area) in fan(&part) {
            let (u, v) = (b - a, c - a);
            let (nx, ny, nz) = (u.y * v.z - u.z * v.y, u.z * v.x - u.x * v.z, u.x * v.y - u.y * v.x);
            r.area_2d += area;
            r.area_3d += (nx * nx + ny * ny + nz * nz).sqrt() / 2.0;
            r.triangles += 1;
            r.volume += area * ((a.z + b.z + c.z) / 3.0 - low);
        }
    }
    r
}

/// Gives TIN surface `handle` the elevation analysis `ranges` (color,
/// minimum and maximum elevation), measured on its drawn triangles, in
/// place of the one it has; an empty list removes it.
pub fn set_elevation_ranges(doc: &mut document::Document, handle: Handle, ranges: &[(document::types::Color, f64, f64)]) -> Result<(), document::error::DxfError> {
    let refused = |m: &str| document::error::DxfError::Parse(m.into());
    let measured = if ranges.is_empty() {
        Vec::new()
    } else {
        let triangles = engine_tin(doc, handle).ok_or_else(|| refused("not a surface with triangles"))?.drawn_triangles();
        ranges
            .iter()
            .map(|&(color, low, high)| Some(measured_range(&triangles, c3d::TinElevationRange::word_of(color)?, low, high)))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| refused("an elevation range's color is an index or a true color"))?
    };
    c3d::set_surface_elevation_ranges(doc, handle, &measured)
}

/// The elevation analysis of surface `handle` as [`set_elevation_ranges`]
/// takes it; empty when it has none.
pub fn elevation_ranges(doc: &document::Document, handle: Handle) -> Vec<(document::types::Color, f64, f64)> {
    let Some(document::EntityType::Extended(x)) = doc.get_entity(handle) else { return Vec::new() };
    let ExtendedEntityData::Civil(data) = &x.data else { return Vec::new() };
    let ranges = data.tin_elevation_ranges().unwrap_or_default();
    ranges.iter().filter_map(|r| Some((r.color()?, r.min_elevation, r.max_elevation))).collect()
}

/// Measures the elevation analysis of surface `handle` again after its
/// triangles changed: the codec keeps the ranges with their old values. One
/// that cannot be written again stays as it is; the surface's own change
/// stands either way.
pub fn refresh_elevation_ranges(doc: &mut document::Document, handle: Handle) {
    let ranges = elevation_ranges(doc, handle);
    if !ranges.is_empty() {
        let _ = set_elevation_ranges(doc, handle, &ranges);
    }
}

/// The part of triangle `t` between elevations `lo` and `hi`, appended to
/// `out` as triangles.
fn band_part(t: [[f64; 3]; 3], lo: f64, hi: f64, out: &mut Vec<[f64; 3]>) {
    // Keeps the side of the plane where `inside(z)` is not negative.
    let clip = |poly: Vec<[f64; 3]>, inside: &dyn Fn(f64) -> f64| {
        let mut kept = Vec::with_capacity(poly.len() + 2);
        for (i, &a) in poly.iter().enumerate() {
            let b = poly[(i + 1) % poly.len()];
            let (da, db) = (inside(a[2]), inside(b[2]));
            if da >= 0.0 {
                kept.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let s = da / (da - db);
                kept.push([a[0] + s * (b[0] - a[0]), a[1] + s * (b[1] - a[1]), a[2] + s * (b[2] - a[2])]);
            }
        }
        kept
    };
    let poly = clip(clip(t.to_vec(), &|z| z - lo), &|z| hi - z);
    for i in 1..poly.len().saturating_sub(1) {
        out.extend([poly[0], poly[i], poly[i + 1]]);
    }
}

/// `(minor, major)` contour intervals of the surface style among `handles`.
fn contour_intervals(document: &document::Document, handles: &[u64]) -> Option<(f64, f64)> {
    handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_SURFACE_STYLE")
        .and_then(|style| style.surface_contour_intervals())
}

/// Whether the contour at `z` falls on the `major` interval.
pub fn is_major_contour(z: f64, major: f64) -> bool {
    ((z / major).round() * major - z).abs() < 1e-6 * major.max(1.0)
}

/// The `(minor, major)` contour intervals of surface `handle`'s style.
pub fn surface_intervals(document: &document::Document, handle: Handle) -> Option<(f64, f64)> {
    let Some(EntityType::Extended(x)) = document.get_entity(handle) else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    contour_intervals(document, &data.decode().handles)
}

/// What an object extracted from surface `handle` as its plan component
/// `index` carries, as Civil 3D's extracted objects keep it: the surface's
/// layer, colour, linetype and lineweight, with the style component's own
/// where it names one (a component on layer 0 keeps the surface's layer).
pub fn surface_component_common(document: &document::Document, handle: Handle, index: usize) -> Option<document::entities::EntityCommon> {
    use document::types::{Color, LineWeight};
    let entity = document.get_entity(handle)?;
    let mut common = entity.common().clone();
    common.handle = Handle::NULL;
    common.owner_handle = Handle::NULL;
    common.xdictionary_handle = None;
    common.reactors.clear();
    common.graphic_data = None;
    common.extended_data = Default::default();
    let EntityType::Extended(x) = entity else { return Some(common) };
    let ExtendedEntityData::Civil(data) = &x.data else { return Some(common) };
    let Some(c) = style_components(document, &data.decode().handles, "AECC_SURFACE_STYLE", ViewDirection::Plan).and_then(|cs| cs.get(index).cloned()) else {
        return Some(common);
    };
    if let Some(layer) = document.layers.iter().find(|l| l.handle.value() == c.layer && l.name != "0") {
        common.layer = layer.name.clone();
        common.layer_handle = None;
    }
    if !matches!(c.color, Color::ByBlock | Color::None) {
        common.color = c.color;
    }
    if let Some(lt) = document.line_types.iter().find(|lt| lt.handle.value() == c.linetype && !lt.name.eq_ignore_ascii_case("ByBlock")) {
        common.linetype = lt.name.clone();
        common.linetype_handle = None;
    }
    match c.lineweight {
        w if w >= 0 => common.line_weight = LineWeight::Value(w),
        -1 => common.line_weight = LineWeight::ByLayer,
        _ => {}
    }
    Some(common)
}

/// The contour runs a TIN surface draws: those of its style's major and
/// minor contour components that are shown.
pub fn surface_contours(data: &ToolsetEntity, handle: Handle, document: &document::Document) -> Vec<Vec<[f64; 3]>> {
    let handles = data.decode().handles;
    let Some((minor, major)) = contour_intervals(document, &handles) else { return Vec::new() };
    let built = super::super::corridor::surface(document, handle).map(|b| b.1);
    let Some(surface) = built.or_else(|| surface_tin(data).map(Arc::new)) else { return Vec::new() };
    let components = style_components(document, &handles, "AECC_SURFACE_STYLE", ViewDirection::Plan);
    let shown = |index| component(document, components.as_deref(), index).is_some();
    let (major_shown, minor_shown) = (shown(SURFACE_MAJOR_CONTOUR), shown(SURFACE_MINOR_CONTOUR));
    engine_tin_of(&surface)
        .contours(minor)
        .into_iter()
        .filter(|(z, _)| if is_major_contour(*z, major) { major_shown } else { minor_shown })
        .map(|(_, run)| run.into_iter().map(|p| [p.x, p.y, p.z]).collect())
        .collect()
}

/// Whether a surface is large enough for the question. Measured: the same
/// drawing is asked about or not depending on the memory free before the
/// application starts, whatever the surface style shows: a grid of 360 000
/// nodes is not asked about with 3.8 GB free and is with 2.7 GB, one of
/// 640 000 is not with 5.8 GB, one of 1 000 000 is with 5.7 GB (about
/// 8.5 KB a node); a TIN of 360 000 vertices is not with 3.9 GB and is with
/// 3.3 GB (about 10.4 KB a vertex). The memory counted is the one available
/// as the drawing opens, with what this program itself holds given back.
// ponytail: fitted limits; without a memory figure the node counts measured
// on the first morning's machine stand in.
fn is_large(data: &ToolsetEntity) -> bool {
    const GRID_NODE_BYTES: f64 = 8.5 * 1024.0;
    const TIN_VERTEX_BYTES: f64 = 10.4 * 1024.0;
    let (count, bytes, fallback) = match grid_surface(data) {
        Some(g) => (g.columns.iter().map(|c| c.nodes.len()).sum::<usize>(), GRID_NODE_BYTES, 272_000),
        None => match surface_tin(data) {
            Some(t) => (t.vertices.len(), TIN_VERTEX_BYTES, 256_000),
            None => return false,
        },
    };
    match crate::sysinfo::ram_available_without_us() {
        0 => count >= fallback,
        free => count as f64 * bytes > free as f64,
    }
}

/// The large surfaces the question asks about: those not already drawn
/// with less detail (measured: a drawing whose large surface was saved with
/// less detail opens without the question).
fn large(doc: &document::Document) -> Vec<(Handle, &ToolsetEntity)> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                ExtendedEntityData::Civil(d) if matches!(d.dxf_name.as_str(), "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE") && !is_reduced(d) && is_large(d) => Some((e.common().handle, d)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The names of the drawing's large surfaces the question asks about.
pub fn large_surfaces(doc: &document::Document) -> Vec<String> {
    large(doc).into_iter().map(|(_, d)| d.surface_name().unwrap_or_default()).collect()
}

/// Sets the less detail choice of the drawing's large surfaces, kept in
/// their records (measured: the choice is saved with the drawing); their
/// handles.
pub fn set_large_surfaces_less_detail(doc: &mut document::Document, on: bool) -> Vec<Handle> {
    let handles: Vec<Handle> = large(doc).into_iter().map(|(h, _)| h).collect();
    for h in &handles {
        if let Some(EntityType::Extended(x)) = doc.get_entity_mut(*h) {
            if let ExtendedEntityData::Civil(d) = &mut x.data {
                d.set_surface_less_detail(on);
            }
        }
    }
    handles
}

/// Whether the surface is drawn with less detail; such a surface is rebuilt
/// from its record rather than drawn from the display cache it was saved with.
pub fn is_reduced(data: &ToolsetEntity) -> bool {
    data.surface_less_detail() == Some(true)
}

/// Drawing units a logical pixel of the model view, as last given by
/// [`set_view_scale`] (0 before any).
// ponytail: one value for the whole process, the active drawing's; a second
// drawing open at another scale draws its less-detail surfaces for that one
// until it becomes current again.
static VIEW_SCALE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Sets the model view's scale (drawing units a logical pixel) that the
/// surfaces drawn with less detail pick their contours for.
pub fn set_view_scale(world_per_pixel: f64) {
    VIEW_SCALE.store(world_per_pixel.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn view_scale() -> f64 {
    f64::from_bits(VIEW_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// What a surface drawn with less detail needs between its contours at a
/// view of `world_per_pixel` drawing units a logical pixel; 0 where it
/// shows all its contours. Measured on grids of 1 and 2 units, elevation
/// ranges of 5, 10 and 20 and minor intervals of 0.5 and 1: all contours
/// (majors included) while a device pixel is under 0.2395·spacing^0.485
/// units; past it a first level, a second at √2 times that, no more. A
/// level needs range²·2^(level−1)/100: a range of 10 shows 1 then 2, one of
/// 20 already 2, one of 5 never fewer contours (see [`less_detail_interval`]).
// ponytail: fitted to those samples (the range enters squared because a
// range of 5 is never thinned out at the second level); a TIN takes the mean
// spacing of its points.
pub fn less_detail_step(data: &ToolsetEntity, world_per_pixel: f64) -> f64 {
    if !(world_per_pixel > 0.0 && world_per_pixel.is_finite()) {
        return 0.0;
    }
    let (spacing, range) = cached(data, 0x5u64 << 56, |d| {
        let (spacing, zs): (f64, Vec<f64>) = match grid_surface(d) {
            Some(g) => ((g.spacing.x * g.spacing.y).abs().sqrt(), g.columns.iter().flat_map(|c| c.nodes.iter().flatten().copied()).collect()),
            None => {
                let t = surface_tin(d)?;
                let points: Vec<_> = t.vertices.iter().filter(|v| v.flags & 0x80 != 0 && v.flags & 1 == 0).map(|v| v.position).collect();
                let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
                for p in &points {
                    lo = [lo[0].min(p.x), lo[1].min(p.y)];
                    hi = [hi[0].max(p.x), hi[1].max(p.y)];
                }
                (((hi[0] - lo[0]) * (hi[1] - lo[1]) / points.len().max(1) as f64).sqrt(), points.iter().map(|p| p.z).collect())
            }
        };
        let (lo, hi) = zs.iter().fold((f64::MAX, f64::MIN), |(a, b), z| (a.min(*z), b.max(*z)));
        Some((spacing, if hi > lo { hi - lo } else { 0.0 }))
    });
    let start = 0.2395 * spacing.powf(0.485);
    let device = world_per_pixel / display_scale();
    if start.is_nan() || start <= 0.0 || range <= 0.0 || device < start {
        return 0.0;
    }
    let level = ((2.0 * (device / start).log2()).floor() as i32 + 1).clamp(1, 2);
    range * range / 100.0 * f64::from(1 << (level - 1))
}

/// The contour interval a surface drawn with less detail shows for the
/// style's `minor` interval and the `step` [`less_detail_step`] asks for: the
/// minor interval times the largest power of two not above the step, at most
/// four times it; elevations that fall on a major interval are drawn as
/// majors.
pub fn less_detail_interval(minor: f64, step: f64) -> f64 {
    if minor.is_nan() || minor <= 0.0 || step <= minor {
        return minor;
    }
    minor * (step / minor).log2().floor().clamp(0.0, 2.0).exp2()
}

/// Device pixels to a logical pixel of the screen.
fn display_scale() -> f64 {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: no arguments; returns the system DPI.
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() };
        if dpi > 0 {
            return f64::from(dpi) / 96.0;
        }
    }
    1.0
}

/// The surfaces drawn with less detail, with their record.
pub fn reduced_surfaces(doc: &document::Document) -> Vec<(Handle, &ToolsetEntity)> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                ExtendedEntityData::Civil(d) if matches!(d.dxf_name.as_str(), "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE") && is_reduced(d) => Some((e.common().handle, d)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// A TIN surface's triangulation, or a grid surface's grid as triangles.
pub fn surface_tin(data: &ToolsetEntity) -> Option<TinSurface> {
    data.tin_surface().or_else(|| grid_surface(data).map(|g| g.to_tin()))
}

/// The triangles the surface `handle` has now: those its corridor's rebuild
/// makes, else the ones its record keeps.
pub fn current_tin(document: &document::Document, handle: Handle) -> Option<Arc<TinSurface>> {
    if let Some((_, tin)) = super::super::corridor::surface(document, handle) {
        return Some(tin);
    }
    let Some(EntityType::Extended(x)) = document.get_entity(handle) else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    // The built triangulation, or the snapshot of the last build.
    data.tin_surface().or_else(|| data.tin_snapshot()).or_else(|| surface_tin(data)).map(Arc::new)
}

/// A drawing point as the surface engine takes it.
pub fn engine_point(p: document::types::Vector3) -> ocs_tin::Vector3 {
    ocs_tin::Vector3::new(p.x, p.y, p.z)
}

/// A surface engine point as the drawing takes it.
pub fn drawing_point(p: ocs_tin::Vector3) -> document::types::Vector3 {
    document::types::Vector3::new(p.x, p.y, p.z)
}

/// Metres per unit of the drawing's coordinates (INSUNITS; unitless is
/// metres), the scale the surface engine's tolerances are kept in.
pub fn metres_per_unit(document: &document::Document) -> f64 {
    ocs_tin::metres_per_unit(document.header.insertion_units)
}

/// The surface `handle` (a TIN surface, or a grid surface as triangles) as
/// the surface engine takes it. `None` when it is no surface.
pub fn engine_tin(document: &document::Document, handle: document::Handle) -> Option<ocs_tin::Tin> {
    if let Some((_, tin)) = super::super::corridor::surface(document, handle) {
        return Some(engine_tin_of(&tin));
    }
    let Some(document::EntityType::Extended(x)) = document.get_entity(handle) else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    Some(engine_tin_of(&surface_tin(data)?))
}

/// A surface's triangulation as the surface engine takes it.
pub fn engine_tin_of(tin: &TinSurface) -> ocs_tin::Tin {
    ocs_tin::Tin {
        vertices: tin.vertices.iter().map(|v| engine_point(v.position)).collect(),
        triangles: tin.triangles.iter().map(|t| t.vertices.map(|v| v as usize)).collect(),
        drawn: tin.triangles.iter().map(|t| t.is_visible()).collect(),
    }
}

/// The surface `handle` made ready to be cut, kept while its record is the
/// same: every corridor that stops at it cuts it at each section.
pub(in crate::entities) fn surface_cutter(document: &document::Document, handle: document::Handle) -> Option<std::sync::Arc<ocs_tin::cut::TriangleCut>> {
    let data = arch_of(document, handle.value(), CivilKind::TinSurface).or_else(|| arch_of(document, handle.value(), CivilKind::GridSurface))?;
    let built = super::super::corridor::surface(document, handle);
    let state = built.as_ref().map_or(0, |b| b.0);
    cached(data, (0xC07u64 << 48) ^ state, |d| {
        let tin = built.map(|b| b.1).or_else(|| surface_tin(d).map(Arc::new))?;
        Some(Some(Arc::new(engine_tin_of(&tin).cutter().ok()?)))
    })
}

/// The surface `handle` as [`current_tin`] reads it, made ready to be cut
/// and kept while its record is the same: a section stepped along an
/// alignment cuts it again at each step.
pub fn current_cutter(document: &document::Document, handle: document::Handle) -> Option<std::sync::Arc<ocs_tin::cut::TriangleCut>> {
    let data = arch_of(document, handle.value(), CivilKind::TinSurface).or_else(|| arch_of(document, handle.value(), CivilKind::GridSurface))?;
    let built = super::super::corridor::surface(document, handle);
    let state = built.as_ref().map_or(0, |b| b.0);
    cached(data, (0xC08u64 << 48) ^ state, |d| {
        let tin = built.map(|b| b.1).or_else(|| d.tin_surface().or_else(|| d.tin_snapshot()).or_else(|| surface_tin(d)).map(Arc::new))?;
        Some(Some(Arc::new(engine_tin_of(&tin).cutter().ok()?)))
    })
}

/// A corridor's definition and whether its record holds built sections,
/// kept while the record is the same: a built one takes over a second to
/// read.
pub(in crate::entities) fn corridor_read(data: &ToolsetEntity) -> (Option<std::sync::Arc<document::classes::aec::civil::CorridorDefinition>>, bool) {
    cached(data, 0xC0Du64 << 48, |d| {
        let (definition, sections) = (|| d.corridor_definition(), || d.corridor_sections().is_empty());
        // Each reads the whole record.
        #[cfg(not(target_arch = "wasm32"))]
        let (definition, empty) = rayon::join(definition, sections);
        #[cfg(target_arch = "wasm32")]
        let (definition, empty) = (definition(), sections());
        let definition = definition.map(|mut found| {
            super::super::corridor_surface::name_surfaces(d, &mut found);
            std::sync::Arc::new(found)
        });
        Some((definition, !empty))
    })
}

/// The drawn triangles of surface `handle` with a plan area, as the
/// engine's overlays take a source. Refused when it is no surface or has
/// no such triangle.
pub fn engine_source(document: &document::Document, handle: document::Handle) -> Result<Vec<[ocs_tin::Vector3; 3]>, String> {
    let tin = engine_tin(document, handle).ok_or("a source is not a surface")?;
    ocs_tin::overlay::surface_triangles(tin.drawn_triangles()).map_err(|e| e.0)
}

/// What is kept of each grid file, by record.
type ByRecord<T> = std::sync::Mutex<std::collections::HashMap<Vec<String>, T>>;

/// The grids read from the files beside their drawings, by record.
fn file_grids() -> &'static ByRecord<std::sync::Arc<document::classes::aec::civil::GridSurface>> {
    static GRIDS: std::sync::OnceLock<ByRecord<std::sync::Arc<document::classes::aec::civil::GridSurface>>> = std::sync::OnceLock::new();
    GRIDS.get_or_init(Default::default)
}

/// The member name and date of each grid file, by record: read from the
/// file, or given when the grid was made. Measured: the application names
/// the member as a temporary file (`tmp<hex>.tmp`, not the handle), dates
/// it when the grid was made, and copies the file as it is on a later save
/// (a new name included).
fn file_members() -> &'static ByRecord<(String, zip::DateTime)> {
    static MEMBERS: std::sync::OnceLock<ByRecord<(String, zip::DateTime)>> = std::sync::OnceLock::new();
    MEMBERS.get_or_init(Default::default)
}

/// The local time as a zip date (1980-01-01 where it cannot be read).
fn zip_now() -> zip::DateTime {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: SYSTEMTIME is a struct of integers, for which all zero bytes are a value.
        let mut t = unsafe { std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>() };
        // SAFETY: `t` is a writable SYSTEMTIME.
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        let b = |v: u16| u8::try_from(v).unwrap_or(0);
        zip::DateTime::from_date_and_time(t.wYear, b(t.wMonth), b(t.wDay), b(t.wHour), b(t.wMinute), b(t.wSecond)).unwrap_or_default()
    }
    #[cfg(not(target_os = "windows"))]
    {
        zip::DateTime::default()
    }
}

/// A grid surface's grid, from its record or (a million nodes or more) from
/// the file beside its drawing that [`load_file_grids`] read.
pub fn grid_surface(data: &ToolsetEntity) -> Option<document::classes::aec::civil::GridSurface> {
    data.grid_surface().or_else(|| {
        data.grid_surface_file()?;
        file_grids().lock().ok()?.get(&data.decode().strings).map(|g| (**g).clone())
    })
}

/// Keeps the grid of a surface just made whose nodes go to a file beside
/// the drawing (written with it, see [`write_file_grids`]).
pub fn register_file_grid(data: &ToolsetEntity, grid: document::classes::aec::civil::GridSurface) {
    if data.grid_surface_file().is_some() {
        let key = data.decode().strings;
        if let Ok(mut members) = file_members().lock() {
            let seed = key.iter().rev().find_map(|s| s.strip_suffix(".grs")?.strip_prefix('_').and_then(|h| u64::from_str_radix(h, 16).ok())).unwrap_or(0);
            members.entry(key.clone()).or_insert_with(|| (format!("tmp{:X}.tmp", seed & 0xFFFF), zip_now()));
        }
        if let Ok(mut grids) = file_grids().lock() {
            grids.insert(key, std::sync::Arc::new(grid));
        }
    }
}

/// The file of a grid of the drawing at `dir`/`stem`. The name's ending is
/// read from the drawing: one that would lead out of the folder is refused.
fn grid_file(dir: &std::path::Path, stem: &std::ffi::OsStr, suffix: &str) -> Option<std::path::PathBuf> {
    (!suffix.contains(['/', '\\', ':'])).then(|| dir.join(format!("{}{suffix}", stem.to_string_lossy())))
}

/// Writes the files of the drawing's grids kept beside it, named after the
/// drawing saved at `path` (the reference writes them on every save, a new
/// name included).
pub fn write_file_grids(doc: &document::Document, path: &std::path::Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else { return };
    for e in doc.entities() {
        let EntityType::Extended(x) = e else { continue };
        let ExtendedEntityData::Civil(data) = &x.data else { continue };
        let Some(suffix) = data.grid_surface_file() else { continue };
        let Some(file) = grid_file(dir, stem, &suffix) else { continue };
        let Some(grid) = grid_surface(data) else { continue };
        let member = document::classes::aec::civil::grid_file_member(&grid);
        let write = || -> zip::result::ZipResult<()> {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&file)?);
            let (name, date) = file_members().lock().ok().and_then(|m| m.get(&data.decode().strings).cloned()).unwrap_or_else(|| (format!("tmp{:X}.tmp", e.common().handle.value() & 0xFFFF), zip_now()));
            zip.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(date))?;
            std::io::Write::write_all(&mut zip, &member)?;
            zip.finish().map(|_| ())
        };
        // The drawing names this file: a failed write leaves the grid
        // unreadable on the next open, so say so.
        if let Err(err) = write() {
            log::warn!("grid surface file {stem:?}{suffix} not written: {err}");
        }
    }
}

/// Reads the grid files of the drawing at `path`'s grid surfaces
/// (`<drawing name>_<handle>.grs`, a zip archive of one member), before
/// anything draws them.
pub fn load_file_grids(doc: &document::Document, path: &std::path::Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else { return };
    for e in doc.entities() {
        let EntityType::Extended(x) = e else { continue };
        let ExtendedEntityData::Civil(data) = &x.data else { continue };
        let Some(suffix) = data.grid_surface_file() else { continue };
        let Some(file) = grid_file(dir, stem, &suffix) else { continue };
        let member = std::fs::File::open(&file).ok().and_then(|f| zip::ZipArchive::new(f).ok()).and_then(|mut z| {
            let mut bytes: Vec<u8> = Vec::new();
            let mut m = z.by_index(0).ok()?;
            let named = (m.name().ok()?.to_string(), m.last_modified().unwrap_or_default());
            std::io::Read::read_to_end(&mut m, &mut bytes).ok()?;
            Some((bytes, named))
        });
        if let Some((grid, named)) = member.and_then(|(m, named)| Some((data.grid_surface_from_file(&m)?, named))) {
            let key = data.decode().strings;
            if let Ok(mut members) = file_members().lock() {
                members.insert(key.clone(), named);
            }
            if let Ok(mut grids) = file_grids().lock() {
                grids.insert(key, std::sync::Arc::new(grid));
            }
        }
    }
}

pub(super) fn tin_surface(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    // A corridor rebuilt in this session gives the surface other triangles.
    let built = super::super::corridor::surface(document, Handle::new(handle));
    let state = built.as_ref().map_or(0, |b| b.0);
    let surface_tin = |d: &ToolsetEntity| built.as_ref().map(|b| b.1.clone()).or_else(|| surface_tin(d).map(Arc::new));
    let handles = data.decode().handles;
    let components = style_components(document, &handles, "AECC_SURFACE_STYLE", view);
    let components = components.as_deref();
    let draw = |out: &mut Decoded, index: usize, tag: u64, build: &dyn Fn(&TinSurface) -> Arc<Vec<[f64; 3]>>| {
        if let Some(style) = component(document, components, index) {
            styled_shared(out, Some(style), cached(data, tag ^ state, |d| Some(build(&*surface_tin(d)?))));
        }
    };
    draw(out, SURFACE_TRIANGLES, 1, &|surface| Arc::new(tin_edges(surface)));
    if let Some((minor, major)) = contour_intervals(document, &handles) {
        // Less detail: the contours the model view's scale leaves.
        let minor = if is_reduced(data) { less_detail_interval(minor, less_detail_step(data, view_scale())) } else { minor };
        let is_major = move |z: f64| is_major_contour(z, major);
        let contours = move |surface: &TinSurface, want_major: bool| {
            chains(
                engine_tin_of(surface)
                    .contours(minor)
                    .into_iter()
                    .filter(|(z, _)| is_major(*z) == want_major)
                    .map(|(_, run)| run.into_iter().map(|p| [p.x, p.y, p.z]).collect()),
            )
        };
        let tag = |kind: u64, interval: f64| kind ^ interval.to_bits().rotate_left(8);
        draw(out, SURFACE_MAJOR_CONTOUR, tag(3, major) ^ minor.to_bits(), &|s| Arc::new(contours(s, true)));
        draw(out, SURFACE_MINOR_CONTOUR, tag(4, minor) ^ major.to_bits(), &|s| Arc::new(contours(s, false)));
    }
    // The border over the triangles and the contours: a contour along the
    // border (a plane's edge at a contour elevation) stays under it.
    draw(out, SURFACE_BOUNDARY, 2, &|surface| {
        Arc::new(chains(
            engine_tin_of(surface)
                .boundary()
                .into_iter()
                .map(|run| run.into_iter().map(|p| [p.x, p.y, p.z]).collect()),
        ))
    });
    // Elevations: each analysis range filled in its colour. A surface whose
    // analysis never ran keeps no ranges and draws none, as in Civil 3D.
    if let Some(style) = component(document, components, SURFACE_ELEVATIONS) {
        let bands: Arc<Vec<(document::types::Color, Vec<[f64; 3]>)>> = cached(data, 5 ^ state, |d| {
            let ranges = d.tin_elevation_ranges()?;
            Some(Arc::new(elevation_bands(&*surface_tin(d)?, &ranges)))
        });
        for (color, tris) in bands.iter().filter(|(_, tris)| !tris.is_empty()) {
            out.fills.push(ProxyFill {
                tris: tris.clone(),
                style: ProxyStyle {
                    color: proxy_color(*color),
                    ..style
                },
            });
        }
    }
}

/// Every edge of the drawn triangles once, NaN-separated.
///
/// The per-triangle emission depends only on the triangle's index (a shared
/// edge is emitted by the lower-numbered triangle), so the walk parallelizes
/// over triangle ranges in two passes — count, then fill at prefix offsets —
/// and the assembled points are exactly the sequential walk's. The wasm build
/// (no rayon) and the tests keep the sequential walk.
pub(super) fn tin_edges(surface: &TinSurface) -> Vec<[f64; 3]> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        tin_edges_parallel(surface)
    }
    #[cfg(target_arch = "wasm32")]
    {
        tin_edges_sequential(surface)
    }
}

/// Whether triangle `index` emits `edge`: a shared edge between two drawn
/// triangles is emitted by the lower-numbered one.
fn tin_edge_emitted(surface: &TinSurface, index: usize, edge: usize) -> bool {
    let triangle = &surface.triangles[index];
    if !triangle.is_visible() {
        return false;
    }
    let neighbor = triangle.neighbors[edge];
    !(neighbor >= 0 && surface.triangles[neighbor as usize].is_visible() && (neighbor as usize) < index)
}

/// The edges of triangles `range` into `out`, which is exactly their
/// assembled length; `first` says no edge was emitted before `range`, whose
/// own first edge then carries no NaN separator.
fn tin_edges_fill(out: &mut [[f64; 3]], surface: &TinSurface, range: std::ops::Range<usize>, mut first: bool) {
    let at = |v: u32| {
        let p = surface.vertices[v as usize].position;
        [p.x, p.y, p.z]
    };
    let mut w = 0;
    for index in range {
        let triangle = &surface.triangles[index];
        for edge in 0..3 {
            if !tin_edge_emitted(surface, index, edge) {
                continue;
            }
            if !first {
                out[w] = NAN;
                w += 1;
            } else {
                first = false;
            }
            out[w] = at(triangle.vertices[edge]);
            out[w + 1] = at(triangle.vertices[(edge + 1) % 3]);
            w += 2;
        }
    }
    debug_assert_eq!(w, out.len());
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn tin_edges_sequential(surface: &TinSurface) -> Vec<[f64; 3]> {
    let count: usize = (0..surface.triangles.len())
        .map(|index| (0..3).filter(|&edge| tin_edge_emitted(surface, index, edge)).count())
        .sum();
    let mut points = vec![[f64::NAN; 3]; count * 3 - usize::from(count > 0)];
    tin_edges_fill(&mut points, surface, 0..surface.triangles.len(), true);
    points
}

#[cfg(not(target_arch = "wasm32"))]
fn tin_edges_parallel(surface: &TinSurface) -> Vec<[f64; 3]> {
    use rayon::prelude::*;
    let n = surface.triangles.len();
    if n == 0 {
        return Vec::new();
    }
    // ~30 chunks for the million-point surfaces; a small surface gets one.
    const CHUNK: usize = 1 << 16;
    let counts: Vec<usize> = surface
        .triangles
        .par_chunks(CHUNK)
        .enumerate()
        .map(|(chunk, triangles)| {
            (0..triangles.len())
                .map(|k| (0..3).filter(|&edge| tin_edge_emitted(surface, chunk * CHUNK + k, edge)).count())
                .sum()
        })
        .collect();
    let Some(first) = counts.iter().position(|&c| c > 0) else {
        return Vec::new();
    };
    // Each edge writes 3 points (separator + endpoints); the globally first
    // edge is the separator-free one, in the first emitting chunk.
    let lens: Vec<usize> = counts
        .iter()
        .enumerate()
        .map(|(i, &c)| c * 3 - usize::from(i == first))
        .collect();
    let mut points = vec![[f64::NAN; 3]; lens.iter().sum::<usize>()];
    // Split the output once, sequentially, then fill the chunks in parallel.
    let mut slices = Vec::with_capacity(lens.len());
    let mut rest: &mut [[f64; 3]] = &mut points;
    for len in &lens {
        let (chunk_out, tail) = rest.split_at_mut(*len);
        slices.push(chunk_out);
        rest = tail;
    }
    slices
        .into_par_iter()
        .enumerate()
        .for_each(|(i, out)| tin_edges_fill(out, surface, (i * CHUNK)..((i * CHUNK + CHUNK).min(n)), i == first));
    points
}

/// The surface engine the drawing codec builds surface records with:
/// `ocs_tin`, set once with [`use_surface_engine`].
pub(super) struct SurfaceEngine;

static SURFACE_ENGINE: SurfaceEngine = SurfaceEngine;

/// Sets `ocs_tin` as the codec's surface engine (once; later calls do
/// nothing).
pub fn use_surface_engine() {
    c3d::set_surface_engine(&SURFACE_ENGINE);
}

fn engine_kind(kind: c3d::TinBoundaryType) -> ocs_tin::BoundaryKind {
    match kind {
        c3d::TinBoundaryType::Outer => ocs_tin::BoundaryKind::Outer,
        c3d::TinBoundaryType::Hide => ocs_tin::BoundaryKind::Hide,
        c3d::TinBoundaryType::Show => ocs_tin::BoundaryKind::Show,
        c3d::TinBoundaryType::DataClip => ocs_tin::BoundaryKind::DataClip,
    }
}

pub(in crate::entities) fn engine_definition(definition: &c3d::TinDefinition) -> ocs_tin::definition::TinDefinition {
    use ocs_tin::definition::{TinBreaklineType as B, TinLines, TinOperation as O};
    let v2 = |p: document::types::Vector2| ocs_tin::Vector2::new(p.x, p.y);
    let points = |p: &[document::types::Vector3]| p.iter().map(|p| engine_point(*p)).collect::<Vec<_>>();
    let lines = |l: &c3d::TinLines| TinLines {
        polylines: l.polylines.iter().map(|p| points(p)).collect(),
        mid_ordinate: l.mid_ordinate,
        maximum_distance: l.maximum_distance,
        weeding_distance: l.weeding_distance,
        weeding_angle: l.weeding_angle,
    };
    let operation = match &definition.operation {
        c3d::TinOperation::AddPoints(p) => O::AddPoints(points(p)),
        c3d::TinOperation::Breaklines(kind, l) => O::Breaklines(
            match kind {
                c3d::TinBreaklineType::Standard => B::Standard,
                c3d::TinBreaklineType::Proximity => B::Proximity,
                c3d::TinBreaklineType::NonDestructive => B::NonDestructive,
            },
            lines(l),
        ),
        c3d::TinOperation::Contours(l) => O::Contours(lines(l)),
        c3d::TinOperation::Boundary { boundary_type, non_destructive, lines: l } => O::Boundary { boundary_type: engine_kind(*boundary_type), non_destructive: *non_destructive, lines: lines(l) },
        c3d::TinOperation::AddVertex(p) => O::AddVertex(engine_point(*p)),
        c3d::TinOperation::DeleteVertex(p) => O::DeleteVertex(v2(*p)),
        c3d::TinOperation::MoveVertex { from, to } => O::MoveVertex { from: v2(*from), to: v2(*to) },
        c3d::TinOperation::VertexElevation(p) => O::VertexElevation(engine_point(*p)),
        c3d::TinOperation::SwapEdge(p) => O::SwapEdge(v2(*p)),
        c3d::TinOperation::AddLine(a, b) => O::AddLine(v2(*a), v2(*b)),
        c3d::TinOperation::DeleteLine(p) => O::DeleteLine(v2(*p)),
        c3d::TinOperation::Raise(d) => O::Raise(*d),
        c3d::TinOperation::PasteSurface => O::PasteSurface,
        c3d::TinOperation::DrawingObjects { object_type, maintain_edges, points: p } => O::DrawingObjects { object_type: *object_type, maintain_edges: *maintain_edges, points: points(p) },
        _ => O::Other,
    };
    ocs_tin::definition::TinDefinition { operation }
}

fn engine_triangles(t: &[[document::types::Vector3; 3]]) -> Vec<[ocs_tin::Vector3; 3]> {
    t.iter().map(|t| t.map(engine_point)).collect()
}

fn drawing_overlay((vertices, triangles, hidden): (Vec<ocs_tin::Vector3>, Vec<[usize; 3]>, Vec<bool>)) -> c3d::Overlay {
    (vertices.into_iter().map(drawing_point).collect(), triangles, hidden)
}

impl c3d::SurfaceEngine for SurfaceEngine {
    fn build(&self, definitions: &[c3d::TinDefinition], crossing: c3d::TinCrossingElevation, pasted: &[Vec<Vec<[document::types::Vector3; 3]>>], unit: f64) -> Option<(c3d::Triangulation, Vec<bool>)> {
        use ocs_tin::definition::TinCrossingElevation as C;
        let definitions: Vec<_> = definitions.iter().map(engine_definition).collect();
        let crossing = match crossing {
            c3d::TinCrossingElevation::UseNone => C::UseNone,
            c3d::TinCrossingElevation::UseFirst => C::UseFirst,
            c3d::TinCrossingElevation::UseLast => C::UseLast,
            c3d::TinCrossingElevation::UseAverage => C::UseAverage,
        };
        let pasted: Vec<Vec<_>> = pasted.iter().map(|p| p.iter().map(|s| engine_triangles(s)).collect()).collect();
        let (tin, hidden) = ocs_tin::build::build_pasting(&definitions, crossing, &pasted, unit)?;
        Some((c3d::Triangulation { vertices: tin.vertices.into_iter().map(drawing_point).collect(), triangles: tin.triangles }, hidden))
    }

    fn overlay(&self, sources: &[Vec<[document::types::Vector3; 3]>], keep: c3d::MergeKeep, unit: f64) -> Result<c3d::Overlay, String> {
        let keep = match keep {
            c3d::MergeKeep::Minimum => ocs_tin::MergeKeep::Minimum,
            c3d::MergeKeep::Maximum => ocs_tin::MergeKeep::Maximum,
            c3d::MergeKeep::Last => ocs_tin::MergeKeep::Last,
        };
        let sources: Vec<_> = sources.iter().map(|s| engine_triangles(s)).collect();
        ocs_tin::overlay::overlay(&sources, keep, unit).map(drawing_overlay).map_err(|e| e.0)
    }

    fn volume_overlay(&self, base: &[[document::types::Vector3; 3]], comparison: &[[document::types::Vector3; 3]], unit: f64, boundaries: &[(c3d::TinBoundaryType, Vec<Vec<document::types::Vector3>>)]) -> Result<c3d::Overlay, String> {
        let boundaries: Vec<_> = boundaries.iter().map(|(k, rings)| (engine_kind(*k), rings.iter().map(|r| r.iter().map(|p| engine_point(*p)).collect()).collect())).collect();
        ocs_tin::overlay::volume_overlay(&engine_triangles(base), &engine_triangles(comparison), unit, &boundaries).map(drawing_overlay).map_err(|e| e.0)
    }

    fn grid_volume(&self, base: Vec<[document::types::Vector3; 3]>, comparison: Vec<[document::types::Vector3; 3]>, spacing: document::types::Vector2, orientation: f64) -> Result<c3d::GridNodes, String> {
        let g = ocs_tin::volume::grid_volume(engine_triangles(&base), engine_triangles(&comparison), ocs_tin::Vector2::new(spacing.x, spacing.y), orientation).map_err(|e| e.0)?;
        Ok(c3d::GridNodes {
            first_column: g.first_column,
            first_row: g.first_row,
            rows: g.rows,
            columns: g.columns.into_iter().map(|(first_row, nodes)| c3d::GridColumn { first_row, nodes }).collect(),
        })
    }
}
