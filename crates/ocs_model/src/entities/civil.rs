//! Civil 3D entities, drawn from the geometry their class body stores.
//!
//! The drawing's proxy graphics for these classes are only a bounding box,
//! so each kind is rebuilt from the decoded record.

use document::classes::ToolsetEntity;
use document::classes::aec::civil as c3d;
use document::classes::ToolsetObject;
use document::classes::aec::civil::{
    display_station, parse_format, property, AlignmentPiece, CogoPoint, AssemblyLayout, CivilKind, DisplayComponent, LabelPart, LabelText,
    ProfilePiece, ProfileViewFrame, TinSurface, ViewAxis, ViewDirection,
};
use document::objects::ObjectType;
use document::entities::{EntityType, ExtendedEntityData};
use document::types::Handle;
use std::sync::Arc;

use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::proxy_graphics::{
    Decoded, LT_BYBLOCK, LT_BYLAYER, MarkerSize, ProxyColor, ProxyFill, ProxyMarker, ProxyPolyline, ProxyStyle, ProxyText,
};
use document::types::Vector2;

mod ground;
mod model;
mod views;
pub use ground::{follow_surface, ground_runs, holds_its_ground, profile_runs};
pub use views::view_sources;
pub use model::{bodies, has_model, model, part_points};
pub(super) use model::outline;

const NAN: [f64; 3] = [f64::NAN; 3];

type Key = (usize, usize);
/// The COGO point database, shared by every point entity: cheap (handle,
/// byte length) fingerprint -> (records' full-bytes content key, points).
type CogoPointCache = std::collections::HashMap<u64, (u64, std::sync::Arc<Vec<CogoPoint>>)>;
/// One point group: its numbers, its style references and its overrides.
type PointGroup = (std::sync::Arc<Vec<u32>>, Vec<u64>, Option<document::classes::aec::civil::PointGroupOverrides>);

/// Decoded geometry of the slow kinds (TIN, corridor), keyed by the record
/// bytes it came from; an edited record has new bytes and decodes again.
/// Callers that decode megabyte buffers (a TIN surface's edge set) cache
/// `Arc<_>`: a hit then hands out the shared buffer instead of a full copy,
/// and every consumer between the cache and the wire pipeline reads it in
/// place.
/// Entry cap for the decode cache below: the LRU evicts least-recently-used
/// decoded records (a miss rebuilds deterministically from the raw bytes).
const CIVIL_CACHE_MAX_ENTRIES: usize = 256;

fn cached<T: Clone + Default + Send + Sync + 'static>(
    data: &ToolsetEntity,
    tag: u64,
    build: impl FnOnce(&ToolsetEntity) -> Option<T>,
) -> T {
    use std::any::Any;
    use std::num::NonZeroUsize;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<lru::LruCache<(Key, u64), Arc<dyn Any + Send + Sync>>>> =
        OnceLock::new();
    let Some(raw) = data.raw_dwg_data.as_ref() else {
        return build(data).unwrap_or_default();
    };
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        raw.hash(&mut hasher);
        ((hasher.finish() as usize, raw.len()), tag)
    };
    let cache = CACHE.get_or_init(|| {
        Mutex::new(lru::LruCache::new(
            NonZeroUsize::new(CIVIL_CACHE_MAX_ENTRIES).expect("nonzero cache capacity"),
        ))
    });
    let hit = cache.lock().ok().and_then(|mut c| c.get(&key).cloned());
    if let Some(value) = hit.and_then(|hit| hit.downcast_ref::<T>().cloned()) {
        return value;
    }
    let value = build(data).unwrap_or_default();
    if let Ok(mut c) = cache.lock() {
        c.put(key, Arc::new(value.clone()));
    }
    value
}

/// Every line a Civil 3D object draws, for picking and extents.
pub fn render(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Option<RenderEntity> {
    // A drawn display cache is what the object draws; it is picked as a proxy.
    let cached = document
        .get_entity(Handle::new(handle))
        .and_then(|e| e.common().graphic_data.as_deref())
        .is_some_and(crate::entities::bounds::civil_drawn_cache);
    if cached && super::corridor::shown(document, data).is_none() {
        return None;
    }
    let drawn = decoded(data, handle, document)?;
    let points = chains(drawn.polylines.into_iter().map(|p| Arc::unwrap_or_clone(p.points)));
    (points.len() >= 2).then(|| RenderEntity {
        object: RenderObject::Lines(points),
        snap_pts: Vec::new(),
        tangent_geoms: Vec::new(),
        key_vertices: Vec::new(),
        fill_tris: Vec::new(),
        pick_tris: Vec::new(),
    })
}

/// Display components of the first `class` style among `handles` in `view`.
fn style_components(document: &document::Document, handles: &[u64], class: &str, view: ViewDirection) -> Option<Vec<DisplayComponent>> {
    let style = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == class)?;
    Some(style.display_components_in(view))
}

/// How component `index` of a style draws, `None` when the style hides it.
/// Without a style the object's own properties apply. A component on layer
/// 0 draws on the object's layer, as Civil 3D does.
fn component(document: &document::Document, components: Option<&[DisplayComponent]>, index: usize) -> Option<ProxyStyle> {
    let Some(components) = components else {
        return Some(ProxyStyle::default());
    };
    let c = components.get(index)?;
    if !c.visible {
        return None;
    }
    let layer = document
        .layers
        .iter()
        .position(|l| l.handle.value() == c.layer && l.name != "0")
        .map(|i| i as u32);
    let by = |name: &str, wanted: &str| name.eq_ignore_ascii_case(wanted);
    let linetype = match document.line_types.iter().find(|lt| lt.handle.value() == c.linetype) {
        Some(lt) if by(&lt.name, "ByBlock") => LT_BYBLOCK,
        Some(lt) if !by(&lt.name, "ByLayer") => document
            .line_types
            .iter()
            .filter(|t| !by(&t.name, "ByLayer") && !by(&t.name, "ByBlock"))
            .position(|t| t.handle == lt.handle)
            .map_or(LT_BYLAYER, |i| i as u32),
        _ => LT_BYLAYER,
    };
    Some(ProxyStyle {
        color: proxy_color(c.color),
        layer,
        linetype,
        lineweight: c.lineweight,
    })
}

fn proxy_color(color: document::types::Color) -> ProxyColor {
    use document::types::Color;
    match color {
        Color::ByLayer => ProxyColor::ByLayer,
        Color::ByBlock | Color::None => ProxyColor::ByBlock,
        Color::Index(i) => ProxyColor::Aci(i),
        Color::Rgb { r, g, b } => ProxyColor::Rgb(r, g, b),
    }
}

/// Lines drawn with a component's style; nothing when it is hidden.
fn styled(out: &mut Decoded, style: Option<ProxyStyle>, points: Vec<[f64; 3]>) {
    styled_shared(out, style, Arc::new(points))
}

/// Same, for points another holder (the decoded-geometry cache) already owns:
/// the buffer is shared, not copied.
fn styled_shared(out: &mut Decoded, style: Option<ProxyStyle>, points: Arc<Vec<[f64; 3]>>) {
    if let Some(style) = style {
        if points.len() > 1 {
            out.polylines.push(ProxyPolyline { points, style });
        }
    }
}

/// Surface style components in plan view (`SurfaceDisplayStyleType`).
const SURFACE_TRIANGLES: usize = 1;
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
    let built = super::corridor::surface(document, handle).map(|b| b.1);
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
    if !(start > 0.0) || range <= 0.0 || device < start {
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
    if !(minor > 0.0) || step <= minor {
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
    if let Some((_, tin)) = super::corridor::surface(document, handle) {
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
    if let Some((_, tin)) = super::corridor::surface(document, handle) {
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
pub(super) fn surface_cutter(document: &document::Document, handle: document::Handle) -> Option<std::sync::Arc<ocs_tin::cut::TriangleCut>> {
    let data = arch_of(document, handle.value(), CivilKind::TinSurface).or_else(|| arch_of(document, handle.value(), CivilKind::GridSurface))?;
    let built = super::corridor::surface(document, handle);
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
    let built = super::corridor::surface(document, handle);
    let state = built.as_ref().map_or(0, |b| b.0);
    cached(data, (0xC08u64 << 48) ^ state, |d| {
        let tin = built.map(|b| b.1).or_else(|| d.tin_surface().or_else(|| d.tin_snapshot()).or_else(|| surface_tin(d)).map(Arc::new))?;
        Some(Some(Arc::new(engine_tin_of(&tin).cutter().ok()?)))
    })
}

/// A corridor's definition and whether its record holds built sections,
/// kept while the record is the same: a built one takes over a second to
/// read.
pub(super) fn corridor_read(data: &ToolsetEntity) -> (Option<std::sync::Arc<document::classes::aec::civil::CorridorDefinition>>, bool) {
    cached(data, 0xC0Du64 << 48, |d| {
        let (definition, sections) = (|| d.corridor_definition(), || d.corridor_sections().is_empty());
        // Each reads the whole record.
        #[cfg(not(target_arch = "wasm32"))]
        let (definition, empty) = rayon::join(definition, sections);
        #[cfg(target_arch = "wasm32")]
        let (definition, empty) = (definition(), sections());
        let definition = definition.map(|mut found| {
            super::corridor_surface::name_surfaces(d, &mut found);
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

/// The grids read from the files beside their drawings, by record.
fn file_grids() -> &'static std::sync::Mutex<std::collections::HashMap<Vec<String>, std::sync::Arc<document::classes::aec::civil::GridSurface>>> {
    static GRIDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<Vec<String>, std::sync::Arc<document::classes::aec::civil::GridSurface>>>> = std::sync::OnceLock::new();
    GRIDS.get_or_init(Default::default)
}

/// The member name and date of each grid file, by record: read from the
/// file, or given when the grid was made. Measured: the application names
/// the member as a temporary file (`tmp<hex>.tmp`, not the handle), dates
/// it when the grid was made, and copies the file as it is on a later save
/// (a new name included).
fn file_members() -> &'static std::sync::Mutex<std::collections::HashMap<Vec<String>, (String, zip::DateTime)>> {
    static MEMBERS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<Vec<String>, (String, zip::DateTime)>>> = std::sync::OnceLock::new();
    MEMBERS.get_or_init(Default::default)
}

/// The local time as a zip date (1980-01-01 where it cannot be read).
fn zip_now() -> zip::DateTime {
    #[cfg(target_os = "windows")]
    {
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

/// Writes the files of the drawing's grids kept beside it, named after the
/// drawing saved at `path` (the reference writes them on every save, a new
/// name included).
pub fn write_file_grids(doc: &document::Document, path: &std::path::Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else { return };
    for e in doc.entities() {
        let EntityType::Extended(x) = e else { continue };
        let ExtendedEntityData::Civil(data) = &x.data else { continue };
        let Some(suffix) = data.grid_surface_file() else { continue };
        let Some(grid) = grid_surface(data) else { continue };
        let member = document::classes::aec::civil::grid_file_member(&grid);
        let write = || -> zip::result::ZipResult<()> {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join(format!("{}{suffix}", stem.to_string_lossy())))?);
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
        let file = dir.join(format!("{}{suffix}", stem.to_string_lossy()));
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

fn tin_surface(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    // A corridor rebuilt in this session gives the surface other triangles.
    let built = super::corridor::surface(document, Handle::new(handle));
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

/// Feature lines of a corridor, each code's group drawn with the feature
/// line style the corridor gives that code.
fn corridor(data: &ToolsetEntity, document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    if let Some(drawn) = super::corridor::shown(document, data) {
        return rebuilt_corridor(data, &drawn, document, view, out);
    }
    let baselines: Vec<Vec<Vec<[f64; 3]>>> = cached(data, 0, |data| {
        Some(
            data.corridor_baselines()
                .into_iter()
                .map(|groups| {
                    groups
                        .into_iter()
                        .map(|group| {
                            chains(
                                group
                                    .into_iter()
                                    .map(|run| run.into_iter().map(|(_, p)| [p.x, p.y, p.z]).collect()),
                            )
                        })
                        .collect()
                })
                .collect(),
        )
    });
    // Body handles: a null, the corridor style, the code set style, then
    // one feature line style per code, in code order.
    let handles = body_handles(data);
    corridor_links(data, &handles, document, view, out);
    let styles: Vec<&ToolsetObject> = handles
        .iter()
        .skip(3)
        .map_while(|h| object_arch(document, *h).filter(|o| o.dxf_name == "AECC_FEATURELINE_STYLE"))
        .collect();
    for groups in baselines {
        // ponytail: a code without feature lines has no group, so a
        // baseline's groups and the codes pair up only when their counts
        // match; otherwise the corridor keeps its own properties. Pair them
        // by code once the corridor's assembly codes are decoded.
        let matched = styles.len() == groups.len();
        for (index, points) in groups.into_iter().enumerate() {
            let style = if matched {
                let components = styles[index].display_components_in(view);
                // Feature line style component 0: the line.
                component(document, Some(&components), 0)
            } else {
                Some(ProxyStyle::default())
            };
            styled(out, style, points);
        }
    }
}

/// The references in an object's body. A corridor holds millions of texts,
/// which `decode` reads too.
fn body_handles(data: &ToolsetEntity) -> Vec<u64> {
    data.typed_handles().into_iter().map(|(handle, _)| handle).collect()
}

/// A corridor rebuilt in this session: its links, then its feature lines
/// in the style the corridor gives their code, else the code set does.
fn rebuilt_corridor(data: &ToolsetEntity, drawn: &super::corridor::Drawn, document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    let handles = body_handles(data);
    draw_links(&drawn.links, &handles, document, view, out);
    let own: Vec<u64> = handles
        .iter()
        .skip(3)
        .copied()
        .take_while(|h| object_arch(document, *h).is_some_and(|o| o.dxf_name == "AECC_FEATURELINE_STYLE"))
        .collect();
    let codes = data.corridor_point_codes();
    let entries = handles.get(2).and_then(|h| object_arch(document, *h)).map(|c| c.code_set()).unwrap_or_default();
    for (code, points) in &drawn.lines {
        let of_corridor = codes.iter().position(|c| c == code).filter(|_| own.len() == codes.len()).map(|i| own[i]);
        let of_set = || code_set_styles(document, &entries, &[], std::slice::from_ref(code), "AECC_FEATURELINE_STYLE", 0, 0).pop();
        let style = match of_corridor.or_else(of_set) {
            Some(style) => style_component(document, style, 0, view),
            None => Some(ProxyStyle::default()),
        };
        styled(out, style, points.clone());
    }
}

/// A corridor baseline: its first station, its alignment and its profile.
type BaselineRun = (f64, Vec<Vector2>, Vec<Vec<Vector2>>);

/// The baselines of a corridor in their order, `None` for one whose
/// alignment does not read.
fn baseline_runs(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<Option<BaselineRun>>> {
    let run = |b: &c3d::CorridorBaseline| {
        let alignment = arch_of(document, b.alignment, CivilKind::Alignment)?;
        let profile = arch_of(document, b.profile, CivilKind::Profile).map(|p| p.profile_polylines()).unwrap_or_default();
        Some((alignment.alignment_start_station().unwrap_or(0.0), alignment.alignment_polylines().into_iter().next()?, profile))
    };
    Some(corridor_read(data).0?.baselines.iter().map(run).collect())
}

/// Where the points of built stations are on a baseline. The points of one
/// station follow each other, so its place is looked for once.
struct OnBaseline<'a> {
    run: &'a BaselineRun,
    /// The station asked for last, its point, direction and elevation.
    last: Option<(f64, Option<(Vector2, Vector2, f64)>)>,
}

impl<'a> OnBaseline<'a> {
    fn new(run: &'a BaselineRun) -> Self {
        Self { run, last: None }
    }

    /// Offsets are positive to the right of the alignment.
    fn place(&mut self, at: &c3d::CorridorPoint) -> Option<[f64; 3]> {
        let (start, run, profile) = self.run;
        let found = match self.last {
            Some((station, found)) if station == at.station => found,
            _ => {
                let found = point_at(run, at.station - start).map(|(p, d)| (p, d, elevation_at(profile, at.station).unwrap_or(0.0)));
                self.last = Some((at.station, found));
                found
            }
        };
        let (p, d, base) = found?;
        Some([p.x + d.y * at.offset, p.y - d.x * at.offset, base + at.elevation])
    }
}

/// The links of the corridor's applied subassemblies at each built station,
/// placed by station and offset on their baseline's alignment, at their
/// elevation above its profile, and styled by their codes through the
/// corridor's code set style (measured: the links at a station and their
/// codes as the application lists them).
fn corridor_links(data: &ToolsetEntity, handles: &[u64], document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    // ponytail: cached on the corridor record alone; an alignment edited
    // without the corridor rebuilt keeps the links where they were.
    let links: Vec<(Vec<String>, Vec<[f64; 3]>)> = cached(data, 1, |data| {
        let runs = baseline_runs(data, document)?;
        let mut out = Vec::new();
        for section in data.corridor_sections() {
            let Some(Some(run)) = runs.get(section.baseline) else { continue };
            let mut baseline = OnBaseline::new(run);
            for applied in section.subassemblies {
                for link in applied.links {
                    let points: Option<Vec<[f64; 3]>> = link.points.iter().map(|&i| baseline.place(applied.points.get(i)?)).collect();
                    if let Some(points) = points.filter(|p| p.len() >= 2) {
                        out.push((link.codes, points));
                    }
                }
            }
        }
        Some(out)
    });
    draw_links(&links, handles, document, view, out);
}

/// Links in their order, each styled by its codes through the corridor's
/// code set style.
fn draw_links(links: &[(Vec<String>, Vec<[f64; 3]>)], handles: &[u64], document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    let code_set = handles.get(2).and_then(|h| object_arch(document, *h)).filter(|o| o.dxf_name == "AECC_ROADWAY_STYLE_SET");
    let entries = code_set.map(|c| c.code_set()).unwrap_or_default();
    let defaults = code_set.map(|c| c.code_set_defaults()).unwrap_or_default();
    // A link with several codes draws once, in the style of its last code
    // the code set lists (measured: a "Top, Datum, Median" link in the
    // median's style, a "SubBase, Datum" one in the datum's), and the links
    // in their record order, so a later one covers an earlier one in plan.
    for (codes, points) in links {
        if let Some(style) = code_set_styles(document, &entries, &defaults, codes, "AECC_ROADWAYLINK_STYLE", 1, 4).last() {
            styled(out, style_component(document, *style, 0, view), points.clone());
        }
    }
}

/// Alignment style components in plan view (`AlignmentDisplayStyleType`),
/// drawn only outside the alignment's masked station ranges.
fn alignment(data: &ToolsetEntity, document: &document::Document, view: ViewDirection, out: &mut Decoded) {
    let components = style_components(document, &data.decode().handles, "AECC_ALIGNMENT_STYLE", view);
    let masks = data.alignment_masked_ranges();
    let mut station = data.alignment_start_station().unwrap_or(0.0);
    for (piece, points) in data.alignment_pieces() {
        let index = match piece {
            AlignmentPiece::Line => 0,
            AlignmentPiece::Curve => 1,
            AlignmentPiece::Spiral => 2,
        };
        let style = component(document, components.as_deref(), index);
        for run in unmasked(&points, station, &masks) {
            styled(out, style, run.into_iter().map(|p| [p.x, p.y, 0.0]).collect());
        }
        station += points.windows(2).map(|w| w[0].distance(&w[1])).sum::<f64>();
    }
}

/// Whether `station` lies in a masked range.
fn masked(station: f64, masks: &[(f64, f64)]) -> bool {
    masks.iter().any(|&(from, to)| station > from && station < to)
}

/// Parts of a polyline starting at station `start` outside `masks`, cut
/// exactly at the range ends.
fn unmasked(points: &[Vector2], start: f64, masks: &[(f64, f64)]) -> Vec<Vec<Vector2>> {
    if masks.is_empty() {
        return vec![points.to_vec()];
    }
    let mut out = Vec::new();
    let mut current: Vec<Vector2> = Vec::new();
    let mut station = start;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(&b);
        // Split this segment at every range end inside it.
        let mut cuts: Vec<f64> = masks
            .iter()
            .flat_map(|&(from, to)| [from, to])
            .filter(|&s| s > station && s < station + length)
            .collect();
        cuts.sort_by(f64::total_cmp);
        let mut s0 = station;
        let mut p0 = a;
        for s1 in cuts.into_iter().chain([station + length]) {
            let p1 = if length > 0.0 { a + (b - a) * ((s1 - station) / length) } else { b };
            if masked((s0 + s1) / 2.0, masks) {
                if current.len() > 1 {
                    out.push(std::mem::take(&mut current));
                }
                current.clear();
            } else {
                if current.is_empty() {
                    current.push(p0);
                }
                current.push(p1);
            }
            s0 = s1;
            p0 = p1;
        }
        station += length;
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// A marker style's point symbol at `at` (`Marker::kind` bits: low 2 plus,
/// 3 cross, 4 tick; +32 circle, +64 square).
fn marker(out: &mut Decoded, style: Option<ProxyStyle>, at: Vector2, symbol: &document::classes::aec::civil::Marker, scale: f64) {
    let size = symbol.size * if symbol.absolute { 1.0 } else { scale };
    let p = |x: f64, y: f64| [at.x + x, at.y + y, 0.0];
    if symbol.kind & 32 != 0 {
        let r = size / 2.0;
        styled(out, style, (0..=48).map(|i| {
            let a = i as f64 / 48.0 * std::f64::consts::TAU;
            p(r * a.cos(), r * a.sin())
        }).collect());
    }
    if symbol.kind & 64 != 0 {
        let h = size / 2.0;
        styled(out, style, vec![p(-h, -h), p(-h, h), p(h, h), p(h, -h), p(-h, -h)]);
    }
    match symbol.kind & 31 {
        2 => {
            styled(out, style, vec![p(-size, 0.0), p(size, 0.0)]);
            styled(out, style, vec![p(0.0, -size), p(0.0, size)]);
        }
        3 => {
            let d = size * std::f64::consts::FRAC_1_SQRT_2;
            styled(out, style, vec![p(-d, -d), p(d, d)]);
            styled(out, style, vec![p(-d, d), p(d, -d)]);
        }
        4 => styled(out, style, vec![p(0.0, 0.0), p(0.0, size)]),
        0 => styled(out, style, vec![p(0.0, 0.0), p(0.0, 0.0)]),
        _ => {}
    }
}

/// The marker style object's symbol and its first component's style.
fn marker_style(document: &document::Document, handle: u64) -> Option<(document::classes::aec::civil::Marker, Option<ProxyStyle>)> {
    let object = object_arch(document, handle)?;
    let symbol = object.marker()?;
    let components = object.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h));
    Some((symbol, component(document, Some(&components), 0)))
}

/// An assembly's baseline marker, baseline line and assembly marker, from
/// its style's marker styles (baseline, offset, baseline line, offset line,
/// assembly).
fn assembly(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let origin = data.assembly_layout()?.origin;
    let at = Vector2::new(origin.x, origin.y);
    let style = data
        .decode()
        .handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_ASSEMBLY_STYLE")?;
    let markers = style.decode().handles;
    let scale = drawing_scale(document);
    if let Some((symbol, line_style)) = markers.get(2).and_then(|h| marker_style(document, *h)) {
        let half = symbol.size * if symbol.absolute { 1.0 } else { scale } / 2.0;
        styled(out, line_style, vec![[at.x, at.y + half, 0.0], [at.x, at.y - half, 0.0]]);
    }
    for index in [0, 4] {
        if let Some((symbol, marker_layer)) = markers.get(index).and_then(|h| marker_style(document, *h)) {
            marker(out, marker_layer, at, &symbol, scale);
        }
    }
    Some(())
}

/// A subassembly's links, area borders and point markers at its attachment
/// point, each styled by its code through the code set style: the first
/// code the set lists picks the style; codes the set does not list, or no
/// codes, take the set's defaults.
fn subassembly(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    let shape = data.subassembly_shape()?;
    let assembly = arch_of(document, data.subassembly_assembly()?, CivilKind::Assembly)?;
    let layout = assembly.assembly_layout()?;
    let origin = subassembly_origin(document, &layout, handle, layout.attachments.len())?;
    let code_set = data
        .decode()
        .handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_ROADWAY_STYLE_SET");
    let entries = code_set.map(|c| c.code_set()).unwrap_or_default();
    let defaults = code_set.map(|c| c.code_set_defaults()).unwrap_or_default();
    let pick = |codes: &[String], class: &str, uncoded: usize, unlisted: usize| code_set_styles(document, &entries, &defaults, codes, class, uncoded, unlisted);
    let first_component = |style: u64, index: usize| style_component(document, style, index, view);
    let point = |i: u32| {
        let p = origin + shape.points[i as usize];
        [p.x, p.y, 0.0]
    };
    for (index, link) in shape.links.iter().enumerate() {
        let codes = shape.link_codes.get(index).map(Vec::as_slice).unwrap_or(&[]);
        let styles = pick(codes, "AECC_ROADWAYLINK_STYLE", 1, 4);
        // A code set that names no link style (one without items) still shows the links.
        if styles.is_empty() {
            styled(out, Some(ProxyStyle::default()), link.iter().map(|&i| point(i)).collect());
        }
        for style in styles {
            styled(out, first_component(style, 0), link.iter().map(|&i| point(i)).collect());
        }
    }
    for (index, area) in shape.areas.iter().enumerate() {
        let codes = shape.area_codes.get(index).map(Vec::as_slice).unwrap_or(&[]);
        if let Some(border) = area_border(&shape, area) {
            for style in pick(codes, "AECC_ROADWAYSHAPE_STYLE", 2, 5) {
                styled(out, first_component(style, 0), border.iter().map(|&i| point(i)).collect());
            }
        }
    }
    let scale = drawing_scale(document);
    for (index, p) in shape.points.iter().enumerate() {
        let codes = shape.point_codes.get(index).map(Vec::as_slice).unwrap_or(&[]);
        for style in pick(codes, "AECC_ROADWAYMARKER_STYLE", 0, 3) {
            if let Some((symbol, layer_style)) = marker_style(document, style) {
                marker(out, layer_style, origin + *p, &symbol, scale);
            }
        }
    }
    Some(())
}

/// The styles a code set gives an item with `codes`: every code the set
/// lists draws with its own style; codes it does not list, or no codes,
/// take a default (uncoded marker, link, shape, then the same for unlisted
/// codes).
fn code_set_styles(document: &document::Document, entries: &[(String, u64)], defaults: &[u64], codes: &[String], class: &str, uncoded: usize, unlisted: usize) -> Vec<u64> {
    if codes.is_empty() {
        return defaults.get(uncoded).copied().into_iter().collect();
    }
    let listed: Vec<u64> = codes
        .iter()
        .filter_map(|code| {
            entries
                .iter()
                .find(|(c, style)| c == code && object_arch(document, *style).is_some_and(|o| o.dxf_name == class))
                .map(|(_, style)| *style)
        })
        .collect();
    if listed.is_empty() {
        defaults.get(unlisted).copied().into_iter().collect()
    } else {
        listed
    }
}

/// Display component `index` of style `style` in `view`.
fn style_component(document: &document::Document, style: u64, index: usize, view: ViewDirection) -> Option<ProxyStyle> {
    let components = object_arch(document, style)?.display_components_in(view);
    component(document, Some(&components), index)
}

/// Point indices around an area, chaining its links end to end.
fn area_border(shape: &document::classes::aec::civil::SubassemblyShape, area: &[u32]) -> Option<Vec<u32>> {
    let ends = |link: u32| {
        let l = shape.links.get(link as usize)?;
        Some((*l.first()?, *l.last()?))
    };
    let mut remaining: Vec<(u32, u32)> = area.iter().map(|&l| ends(l)).collect::<Option<_>>()?;
    // An area without links has no border (and must not stop the drawing
    // from opening).
    if remaining.is_empty() {
        return None;
    }
    let (a, b) = remaining.remove(0);
    let mut ring = vec![a, b];
    while !remaining.is_empty() {
        let tail = *ring.last()?;
        let position = remaining.iter().position(|&(p, q)| p == tail || q == tail)?;
        let (p, q) = remaining.remove(position);
        ring.push(if p == tail { q } else { p });
    }
    Some(ring)
}

/// Drawing position of a subassembly's origin: the parent point it hangs
/// from, down to the assembly baseline.
fn subassembly_origin(
    document: &document::Document,
    layout: &AssemblyLayout,
    handle: u64,
    depth: usize,
) -> Option<Vector2> {
    let attachment = layout.attachments.iter().find(|a| a.subassembly == handle)?;
    if attachment.parent == 0 {
        return Some(Vector2::new(layout.origin.x, layout.origin.y));
    }
    let parent = arch_of(document, attachment.parent, CivilKind::Subassembly)?.subassembly_shape()?;
    let point = *parent.points.get(attachment.point as usize)?;
    Some(subassembly_origin(document, layout, attachment.parent, depth.checked_sub(1)?)? + point)
}

/// Every edge of the drawn triangles once, NaN-separated.
///
/// The per-triangle emission depends only on the triangle's index (a shared
/// edge is emitted by the lower-numbered triangle), so the walk parallelizes
/// over triangle ranges in two passes — count, then fill at prefix offsets —
/// and the assembled points are exactly the sequential walk's. The wasm build
/// (no rayon) and the tests keep the sequential walk.
fn tin_edges(surface: &TinSurface) -> Vec<[f64; 3]> {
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
fn tin_edges_sequential(surface: &TinSurface) -> Vec<[f64; 3]> {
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

/// NaN-separated polylines.
fn chains(runs: impl Iterator<Item = Vec<[f64; 3]>>) -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    for run in runs.filter(|run| run.len() > 1) {
        if !points.is_empty() {
            points.push(NAN);
        }
        points.extend(run);
    }
    points
}

fn profile_entity(document: &document::Document, handle: u64) -> Option<&ToolsetEntity> {
    let EntityType::Extended(entity) = document.get_entity(Handle::new(handle))? else {
        return None;
    };
    let ExtendedEntityData::Civil(data) = &entity.data else {
        return None;
    };
    (data.civil_kind() == Some(CivilKind::Profile)).then_some(data)
}

/// Pieces of a station/elevation run inside the view's station range.
fn clip_to_view(frame: &ProfileViewFrame, run: &[document::types::Vector2]) -> Vec<Vec<[f64; 3]>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    for p in run {
        if p.x >= frame.station_min && p.x <= frame.station_max {
            let q = frame.to_drawing(p.x, p.y);
            current.push([q.x, q.y, 0.0]);
        } else if current.len() > 1 {
            out.push(std::mem::take(&mut current));
        } else {
            current.clear();
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// Civil 3D's text height when a label component does not set its own
/// (2.5 mm plotted).
const DEFAULT_PLOTTED_HEIGHT: f64 = 0.0025;

/// What a Civil 3D object draws, styled by its style's display
/// components. `None` for classes this module does not draw; an object its
/// style hides draws nothing.
pub fn decoded(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Option<Decoded> {
    decoded_in(data, handle, document, ViewDirection::Plan)
}

fn decoded_in(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection) -> Option<Decoded> {
    let mut out = Decoded::default();
    match data.civil_kind()? {
        CivilKind::TinSurface | CivilKind::GridSurface => tin_surface(data, handle, document, view, &mut out),
        CivilKind::Alignment => alignment(data, document, view, &mut out),
        CivilKind::ProfileView => {
            profile_view(data, document, &mut out);
        }
        CivilKind::Label => {
            label_group(data, handle, document, &mut out);
        }
        CivilKind::SampleLineGroup => {
            let handles = data.decode().handles;
            let group = style_components(document, &handles, "AECC_SAMPLE_LINE_GROUP_STYLE", view);
            let lines = style_components(document, &handles, "AECC_SAMPLE_LINE_STYLE", view);
            // Plan components: the group style's lines, then the sample line
            // style's `SampleLineDisplayStyleType::Lines`.
            // The group has components for the plan alone.
            if view != ViewDirection::Plan || component(document, group.as_deref(), 0).is_some() {
                styled(&mut out, component(document, lines.as_deref(), 0), sample_line_points(data, document).unwrap_or_default());
            }
        }
        CivilKind::Corridor => corridor(data, document, view, &mut out),
        CivilKind::Assembly => {
            assembly(data, document, &mut out);
        }
        CivilKind::Subassembly => {
            subassembly(data, handle, document, view, &mut out);
        }
        CivilKind::Other if data.dxf_name == "AECC_PIPE" => pipe(data, document, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_STRUCTURE" => structure(handle, document, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_PRESSUREPIPE" => pressure_pipe(data, &mut out)?,
        CivilKind::Other if matches!(data.dxf_name.as_str(), "AECC_FITTING" | "AECC_APPURTENANCE") => pressure_part(data, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_FEATURE_LINE" => feature_line(data, handle, document, view, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_GRADING" => grading(handle, document, view, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_COGO_POINT" => cogo_point(data, document, view, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_GRAPH_SECTION_VIEW" => views::section_view(data, document, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_MASS_HAUL_VIEW" => views::mass_haul_view(data, document, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_MASSHAULLINE" => views::mass_haul_line(data, handle, document, &mut out)?,
        CivilKind::Other if data.dxf_name == SURVEY_FIGURE => survey_figure(data, handle, document, view, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_CATCHMENT" => catchment(data, document, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_INTERSECTION" => intersection(data, document, &mut out)?,
        CivilKind::Parcel => parcel(data, handle, document, view, &mut out)?,
        CivilKind::Other if data.dxf_name == "AECC_PARCEL_SEGMENT" => lot_line(handle, document, &mut out)?,
        _ => return None,
    }
    Some(out)
}

/// A parcel without a drawn cache: the boundary of its face in its site's topology.
fn parcel(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    // A parcel union covers the faces of every parcel it joined.
    let faces: Vec<i32> = match data.parcel_entries() {
        Some((_, parts)) => parts.into_iter().flat_map(|e| e.faces).collect(),
        None => vec![data.parcel_face()?.1],
    };
    let site = data.parcel_site()?;
    // The site's container: the topology record that refers to the site.
    // W2: found once and memoized against a fingerprint of the object set
    // plus the topology record's bytes (was: a decode-per-object scan per
    // parcel; measured 20 ms/parcel on 4,569 objects).
    let topology = site_topology(document, site)?;
    let components = style_components(document, &data.decode().handles, "AECC_PARCEL_STYLE", view);
    let style = component(document, components.as_deref(), 0).or(Some(ProxyStyle::default()));
    for run in faces.iter().flat_map(|f| topology.face_polylines(*f)) {
        styled(out, style, run.into_iter().map(|p| [p.x, p.y, 0.0]).collect());
    }
    // The area label: the parcel's name at its label point, in its area
    // label style.
    if let (Some(label), Some(at)) = (label_style(document, &data.decode().handles), data.parcel_label()) {
        let name = document::classes::aec::civil::parcel_name(document, Handle::new(handle)).unwrap_or_default();
        let number = data.parcel_face().map(|f| f.0).or_else(|| data.parcel_entries().map(|(n, _)| n));
        let value = |property: u32, _: &[u32]| match property {
            PARCEL_NAME => Some(name.clone()),
            PARCEL_NUMBER => number.map(|n| n.to_string()),
            _ => None,
        };
        place(out, document, &label, at, 0.0, &value);
    }
    Some(())
}

/// The parcel name field of a parcel area label.
const PARCEL_NAME: u32 = 167_776_259;
/// The parcel number field (labels in the "Style with parcel number" form).
const PARCEL_NUMBER: u32 = 16_809_985;
/// Fields of a parcel segment label: the segment's direction, length,
/// radius and central angle.
const SEGMENT_BEARING: u32 = 33_579_009;
const SEGMENT_LENGTH: u32 = 33_595_393;
const SEGMENT_RADIUS: u32 = 33_583_107;
const SEGMENT_DELTA: u32 = 33_583_106;

/// A direction (radians from east, counterclockwise) as a quadrant
/// bearing: `N90° 00' 00.00"W`, seconds to `precision - 4` places.
fn bearing(direction: f64, options: &[u32]) -> String {
    let (dx, dy) = (direction.cos(), direction.sin());
    let ns = if dy >= -1e-12 { 'N' } else { 'S' };
    let ew = if dx >= -1e-12 { 'E' } else { 'W' };
    // The angle from the north/south axis toward east/west.
    let angle = dx.abs().atan2(dy.abs()).to_degrees();
    format!("{ns}{}{ew}", dms(angle, options))
}

/// Degrees as `D°MM'SS.ss"`: the field's precision option counts the
/// minutes' and seconds' digits (2 minutes, 4 seconds, more the seconds'
/// decimals).
fn dms(degrees: f64, options: &[u32]) -> String {
    // The label format's precision options, 0 to 8 places.
    const PRECISION_0: u32 = 2385;
    let precision = options
        .iter()
        .find(|o| (PRECISION_0..=PRECISION_0 + 8).contains(*o))
        .map_or(4, |o| (o - PRECISION_0) as usize);
    let decimals = precision.saturating_sub(4);
    let scale = 10f64.powi(decimals as i32);
    let total = (degrees * 3600.0 * scale).round() / scale;
    let (d, rest) = ((total / 3600.0).floor(), total - (total / 3600.0).floor() * 3600.0);
    let (m, sec) = ((rest / 60.0).floor(), rest - (rest / 60.0).floor() * 60.0);
    match precision {
        0 => format!("{}°", degrees.round()),
        1 | 2 | 3 => format!("{d}° {m:02}'"),
        _ => {
            let width = if decimals == 0 { 2 } else { 3 + decimals };
            format!("{d}° {m:02}' {sec:0width$.decimals$}\"")
        }
    }
}

/// The sites' topologies, indexed for the whole document and memoized
/// against a fingerprint of the object set: every arch object that carries
/// a topology maps each handle it refers to, so a parcel's site (or a
/// feature line's or lot line's container) resolves by one map lookup.
/// The fingerprint hashes every arch object's (handle, byte length) — a
/// pass with no record decoding — so a hit costs that pass; a miss (an
/// added or removed object) rebuilds the index in one decoding pass.
/// (Was: a decode-per-object scan per parcel; measured 20 ms per parcel on
/// a 4,569-object document, ~1 s across 55 parcels.)
fn site_topology(document: &document::Document, site: u64) -> Option<document::classes::aec::civil::Topology> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex, OnceLock};
    type Index = std::collections::HashMap<u64, document::classes::aec::civil::Topology>;
    static CACHE: OnceLock<Mutex<(u64, Arc<Index>)>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new((0, Arc::default())));
    // Fingerprint pass: no record decoding.
    let fp = {
        let mut hasher = DefaultHasher::new();
        for o in document.objects.values() {
            let ObjectType::Civil(a) = o else { continue };
            (a.handle.value(), a.raw_dwg_data.as_ref().map_or(0, |b| b.len())).hash(&mut hasher);
        }
        hasher.finish()
    };
    let index = {
        let guard = cache.lock().ok()?;
        if guard.0 == fp {
            Arc::clone(&guard.1)
        } else {
            drop(guard);
            // Rebuild: one decoding pass over the objects.
            let mut index: Index = std::collections::HashMap::new();
            for o in document.objects.values() {
                let ObjectType::Civil(a) = o else { continue };
                let Some(topology) = a.topology() else { continue };
                for h in a.decode().handles {
                    index.insert(h, topology.clone());
                }
            }
            let index = Arc::new(index);
            if let Ok(mut guard) = cache.lock() {
                *guard = (fp, Arc::clone(&index));
            }
            index
        }
    };
    index.get(&site).cloned()
}

/// A lot line without a drawn cache: its edge in its site's topology.
/// A lot line's run in its site's topology: its nodes, the crossings
/// with other lot lines among them.
fn lot_line_vertices(handle: u64, document: &document::Document) -> Option<Vec<document::classes::aec::civil::TopologyVertex>> {
    // The lot line's edge: the one carrying its edge id (members also list
    // the site's alignments and parcels, so their order is not the edges').
    let edge = arch_of(document, handle, CivilKind::Other).and_then(|a| a.parcel_segment_edge());
    document.objects.values().find_map(|o| match o {
        ObjectType::Civil(a) => {
            let members = a.site_members();
            let index = members.iter().position(|h| *h == handle)?;
            let topology = a.topology()?;
            let index = match edge.and_then(|id| topology.edge_ids.iter().position(|e| *e == id)) {
                Some(i) => i,
                None if topology.edges.len() == members.len() => index,
                None => return None,
            };
            topology.edges.get(index).cloned()
        }
        _ => None,
    })
}

fn lot_line(handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let run = lot_line_vertices(handle, document)?;
    let topology = document::classes::aec::civil::Topology { edges: vec![run], ..Default::default() };
    let points = topology.edge_points(0).into_iter().map(|p| [p.x, p.y, p.z]).collect();
    styled(out, Some(ProxyStyle::default()), points);
    Some(())
}

/// Where a COGO point entity is, with its elevation.
pub fn cogo_point_position(entity: &EntityType, document: &document::Document) -> Option<glam::DVec3> {
    let EntityType::Extended(x) = entity else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    if data.dxf_name != "AECC_COGO_POINT" {
        return None;
    }
    let p = cogo_point_of(data, document)?;
    Some(glam::DVec3::new(p.position.x, p.position.y, p.position.z))
}

/// A COGO point entity's number, position and raw description (empty when
/// it has none), as a point table lists them.
pub fn cogo_point_row(entity: &EntityType, document: &document::Document) -> Option<(u32, glam::DVec3, String)> {
    let EntityType::Extended(x) = entity else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    if data.dxf_name != "AECC_COGO_POINT" {
        return None;
    }
    let p = cogo_point_of(data, document)?;
    let position = glam::DVec3::new(p.position.x, p.position.y, p.position.z);
    Some((p.number, position, p.description.unwrap_or_default()))
}

/// The point database entry a COGO point entity shows.
/// W1: the whole point database, decoded once and shared by every point
/// entity (was: one full AECC_POINT_NODE decode per point entity; measured
/// 2.2–3.6 ms each, 5.7–8.8 s across 2,405 points). The key hashes every
/// point node's record bytes in handle order, so an edited or renumbered
/// database decodes again.
fn cogo_point_of(data: &ToolsetEntity, document: &document::Document) -> Option<CogoPoint> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<CogoPointCache>> = OnceLock::new();
    let number = data.cogo_point_number()?;
    // Two-level key: the cheap (handle, byte length) fingerprint answers
    // the per-point calls; the records' full bytes are hashed only when the
    // fingerprint changes (an edit), so a same-length edit is caught by any
    // edit that reshapes the object set. See the round report's fidelity note.
    let mut nodes: Vec<&ToolsetObject> = document
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Civil(a) if a.dxf_name == "AECC_POINT_NODE" => Some(a),
            _ => None,
        })
        .collect();
    nodes.sort_by_key(|n| n.handle.value());
    let mut hasher = DefaultHasher::new();
    for n in &nodes {
        (n.handle.value(), n.raw_dwg_data.as_ref().map_or(0, |b| b.len())).hash(&mut hasher);
    }
    let cheap = hasher.finish();
    let mut hasher = DefaultHasher::new();
    hasher.write_u64(cheap);
    for n in &nodes {
        n.raw_dwg_data.hash(&mut hasher);
    }
    let key = hasher.finish();
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().ok()?;
    if let Some((built_key, points)) = cache.get(&cheap).map(|e| (e.0, Arc::clone(&e.1))) {
        if built_key == key {
            // Same nodes at the same shapes as when this entry was built.
            let index = points.binary_search_by_key(&number, |p| p.number).ok()?;
            return Some(points[index].clone());
        }
    }
    let points = match cache.get(&key) {
        Some(_) => Arc::clone(&cache.get(&key).expect("just checked").1),
        None => {
            let mut points: Vec<CogoPoint> = nodes.iter().flat_map(|n| n.cogo_points()).collect();
            points.sort_by_key(|p| p.number);
            let points = Arc::new(points);
            cache.insert(cheap, (key, Arc::clone(&points)));
            points
        }
    };
    let index = points.binary_search_by_key(&number, |p| p.number).ok()?;
    Some(points[index].clone())
}

/// Point style components (`PointDisplayStyleType`).
const POINT_MARKER: usize = 0;
const POINT_LABEL: usize = 1;

/// The point and label styles a COGO point draws with: those of the first
/// point group in the drawing's group order that holds it, unless the point
/// has its own and the group does not override them; the point's own
/// outside every group. A style the group leaves empty draws nothing.
// ponytail: the group node's order is taken as the display order, top first;
// check against a drawing whose groups are reordered.
fn point_styles(point: &CogoPoint, document: &document::Document) -> (u64, u64) {
    for (g, refs, overrides) in point_group_index(document).iter() {
        if !g.contains(&point.number) {
            continue;
        }
        let (label, style) = (refs.first().copied().unwrap_or(0), refs.get(1).copied().unwrap_or(0));
        let o = overrides;
        let pick = |overridden: bool, own: u64, group: u64| if overridden || own == 0 { group } else { own };
        return (
            pick(o.as_ref().is_some_and(|o| o.point_style.is_some()), point.style, style),
            pick(o.as_ref().is_some_and(|o| o.label_style.is_some()), point.label_style, label),
        );
    }
    (point.style, point.label_style)
}

/// The point groups, indexed: each group's numbers, its style references
/// and its overrides, memoized against the group node's and the groups'
/// own records' bytes (was: a group-node and point-group decode per point
/// entity). The groups' records count: a point added to a group rewrites
/// the group (its numbers) and leaves the node as it was, and a new
/// drawing's node can match another drawing's byte for byte.
fn point_group_index(document: &document::Document) -> std::sync::Arc<Vec<PointGroup>> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<std::collections::HashMap<u64, std::sync::Arc<Vec<PointGroup>>>>> = OnceLock::new();
    let mut nodes: Vec<&ToolsetObject> = Vec::new();
    let mut groups: Vec<&ToolsetObject> = Vec::new();
    for o in document.objects.values() {
        match o {
            ObjectType::Civil(a) if a.dxf_name == "AECC_POINT_GROUP_NODE" => nodes.push(a),
            ObjectType::Civil(a) if a.dxf_name == "AECC_POINT_PG" => groups.push(a),
            _ => {}
        }
    }
    nodes.sort_by_key(|n| n.handle.value());
    groups.sort_by_key(|g| g.handle.value());
    let mut hasher = DefaultHasher::new();
    for n in nodes.iter().chain(&groups) {
        n.handle.value().hash(&mut hasher);
        n.raw_dwg_data.hash(&mut hasher);
    }
    let key = hasher.finish();
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().expect("point group cache");
    if let Some(hit) = cache.get(&key) {
        return Arc::clone(hit);
    }
    let mut out: Vec<PointGroup> = Vec::new();
    for node in &nodes {
        for group in node.decode().handles {
            let Some(g) = object_arch(document, group).filter(|g| g.dxf_name == "AECC_POINT_PG") else { continue };
            let numbers: Arc<Vec<u32>> = Arc::new(g.point_group_numbers());
            let refs = g.decode().handles;
            let overrides = g.point_group_overrides();
            out.push((numbers, refs, overrides));
        }
    }
    let out = Arc::new(out);
    cache.insert(key, Arc::clone(&out));
    out
}

/// Whether a COGO point's stored z means it has no elevation.
pub fn has_elevation(z: f64) -> bool {
    z > document::classes::aec::civil::NO_ELEVATION * 0.5
}

/// Everything in `out`, drawn in plan, moved up to the height `z`.
fn lift(out: &mut Decoded, z: f64) {
    for line in &mut out.polylines {
        Arc::make_mut(&mut line.points).iter_mut().for_each(|p| p[2] += z);
    }
    for fill in &mut out.fills {
        fill.tris.iter_mut().for_each(|p| p[2] += z);
    }
    for text in &mut out.texts {
        text.position[2] += z;
    }
}

/// A COGO point: its marker, then its label at the point, at its elevation.
fn cogo_point(data: &ToolsetEntity, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    let point = cogo_point_of(data, document)?;
    let at = Vector2::new(point.position.x, point.position.y);
    let (point_style, label_style) = point_styles(&point, document);
    let components = style_components(document, &[point_style], "AECC_POINT_STYLE", view);
    let symbol = object_arch(document, point_style).and_then(|o| o.marker());
    if let Some(symbol) = &symbol {
        marker(out, component(document, components.as_deref(), POINT_MARKER), at, symbol, drawing_scale(document));
    }
    if component(document, components.as_deref(), POINT_LABEL).is_some() {
        if let Some(style) = object_arch(document, label_style).filter(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE") {
            let style = collector(document, style);
            let elevation = point.position.z;
            let number = point.number;
            let description = point.description.clone().unwrap_or_default();
            let value = move |field: u32, options: &[u32]| match field {
                property::POINT_ELEVATION => has_elevation(elevation).then(|| LabelPart::format_value(options, elevation)),
                POINT_NUMBER_FIELD => Some(number.to_string()),
                POINT_DESCRIPTION_FIELD => Some(description.clone()),
                _ => None,
            };
            // Each component hangs from its anchor on the marker's box
            // (measured on the point labels: number at the top right,
            // elevation at the middle right, description at the bottom
            // right).
            let half = symbol.map_or(0.0, |m| m.size * if m.absolute { 1.0 } else { drawing_scale(document) } / 2.0);
            let mut anchors: Vec<Option<u8>> = style.components.iter().map(|c| c.anchor_point).collect();
            anchors.dedup();
            anchors.sort();
            anchors.dedup();
            for anchor in anchors {
                let keep: Vec<usize> = (0..style.components.len()).filter(|&k| style.components[k].anchor_point == anchor).collect();
                let part = LabelStyle {
                    layer: style.layer,
                    components: keep.iter().map(|&k| style.components[k].clone()).collect(),
                    colors: keep.iter().filter_map(|&k| style.colors.get(k).copied()).collect(),
                    ticks: Vec::new(),
                    lines: Vec::new(),
                    shown_lines: 0,
                    font: style.font.clone(),
                };
                let offset = match anchor {
                    Some(4) => Vector2::new(half, half),
                    Some(9) => Vector2::new(half, 0.0),
                    Some(10) => Vector2::new(half, -half),
                    _ => Vector2::new(0.0, 0.0),
                };
                place(out, document, &part, at + offset, 0.0, &value);
            }
        }
    }
    if has_elevation(point.position.z) {
        lift(out, point.position.z);
    }
    Some(())
}

/// Label fields of a COGO point: its number and its (full) description.
const POINT_NUMBER_FIELD: u32 = 16_797_697;
const POINT_DESCRIPTION_FIELD: u32 = 67_129_348;

/// The Properties field of a COGO point's name, which the codec's point database keeps.
pub const COGO_POINT_NAME: &str = "ext_civil_point_name";

/// The Properties field of a pipe network part's name, which the part's record pins to a slot.
pub const NETWORK_PART_NAME: &str = "ext_civil_part_name";

/// The Properties field of a pipe's slope: its fall from start to end over
/// its plan length, in percent (the codec's `PipeSlope::Fall`).
pub const PIPE_SLOPE: &str = "ext_civil_pipe_slope";

/// The Properties field of a pipe's part size, a choice among its family's
/// catalog sizes.
pub const PIPE_PART_SIZE: &str = "ext_civil_pipe_part_size";

/// A structure's catalog size fields as Properties rows: the field code, the
/// row's field id and its label (the catalog's sizes are in inches).
pub const STRUCTURE_SIZE_FIELDS: [(&str, &str, &str); 18] = [
    ("SID", "ext_civil_structure_size_sid", "Inner Structure Diameter (in)"),
    ("SIW", "ext_civil_structure_size_siw", "Inner Structure Width (in)"),
    ("SIL", "ext_civil_structure_size_sil", "Inner Structure Length (in)"),
    ("SRS", "ext_civil_structure_size_srs", "Rim to Sump Height (in)"),
    ("SBH", "ext_civil_structure_size_sbh", "Barrel Height (in)"),
    ("SCH", "ext_civil_structure_size_sch", "Cone Height (in)"),
    ("WTh", "ext_civil_structure_size_wth", "Wall Thickness (in)"),
    ("FTh", "ext_civil_structure_size_fth", "Floor Thickness (in)"),
    ("SSTh", "ext_civil_structure_size_ssth", "Slab Thickness (in)"),
    ("SFD", "ext_civil_structure_size_sfd", "Frame Diameter (in)"),
    ("SFH", "ext_civil_structure_size_sfh", "Frame Height (in)"),
    ("SFL", "ext_civil_structure_size_sfl", "Frame Length (in)"),
    ("SFW", "ext_civil_structure_size_sfw", "Frame Width (in)"),
    ("SBSH", "ext_civil_structure_size_sbsh", "Bounding Shape Height (in)"),
    ("SBSL", "ext_civil_structure_size_sbsl", "Bounding Shape Length (in)"),
    ("SBSW", "ext_civil_structure_size_sbsw", "Bounding Shape Width (in)"),
    ("SHBTh", "ext_civil_structure_size_shbth", "Headwall Base Thickness (in)"),
    ("SHBW", "ext_civil_structure_size_shbw", "Headwall Base Width (in)"),
];

/// A structure's catalog family (its record's family text) and the current
/// values of the family's size fields, by code, from its part definition.
pub fn structure_part_size(data: &ToolsetEntity, document: &document::Document) -> Option<(String, Vec<(&'static str, f64)>)> {
    if data.dxf_name != "AECC_STRUCTURE" {
        return None;
    }
    let family = data.decode().strings.get(2)?.clone();
    let choices = c3d::network_structure_size_fields(&family);
    if choices.is_empty() {
        return None;
    }
    let fields = object_arch(document, data.pipe_part_definition()?)?.network_part_fields();
    let values = choices
        .iter()
        .filter_map(|(code, _)| Some((*code, fields.iter().find(|f| f.code == *code && f.unit != "mm")?.value)))
        .collect();
    Some((family, values))
}

/// The catalog family and size name of a pipe network part: its part
/// definition's `PrtSN` text, and the pipe family whose sizes list it.
pub fn pipe_part_size(data: &ToolsetEntity, document: &document::Document) -> Option<(&'static str, String)> {
    let strings = object_arch(document, data.pipe_part_definition()?)?.decode().strings;
    let size = (0..strings.len().saturating_sub(6))
        .find(|&i| strings[i] == "AeccNetworkPartDataField" && strings[i + 2] == "PrtSN")
        .map(|i| strings[i + 6].clone())?;
    let family = c3d::network_part_families()
        .into_iter()
        .find(|family| c3d::network_pipe_sizes(family).contains(&size.as_str()))?;
    Some((family, size))
}

/// A pipe network pipe (`AECC_PIPE`) as a section cuts it: its centre
/// line's ends, and its inside and outside diameters in drawing units where
/// its part definition has them (the outside only with a wall thickness).
pub fn pipe_cut_data(data: &ToolsetEntity, document: &document::Document) -> Option<([f64; 3], [f64; 3], Option<f64>, Option<f64>)> {
    let (a, b) = data.pipe_ends()?;
    let size = part_size(document, &data.decode().handles);
    let inner = size.get("PipeInnerDiameter").or_else(|| size.get("BodyGeometry_Diameter")).copied().filter(|v| v.is_finite() && *v > 0.0);
    let outer = match (inner, size.get("WallThickness").copied()) {
        (Some(inner), Some(wall)) if wall.is_finite() && wall >= 0.0 => Some(inner + 2.0 * wall),
        _ => None,
    };
    Some(([a.x, a.y, a.z], [b.x, b.y, b.z], inner, outer))
}

/// The Properties fields of a structure's insertion point, which edit (its
/// elevation is the rim's); moving it takes the connected pipes' ends along.
pub const STRUCTURE_EASTING: &str = "ext_civil_structure_easting";
pub const STRUCTURE_NORTHING: &str = "ext_civil_structure_northing";
pub const STRUCTURE_ELEVATION: &str = "ext_civil_structure_elevation";

/// The Properties fields of a parcel's address and tax id (measured: the
/// Properties palette's Data rows, both editable).
pub const PARCEL_ADDRESS: &str = "ext_civil_parcel_address";
pub const PARCEL_TAX_ID: &str = "ext_civil_parcel_tax_id";
/// The parcel's Information rows the palette writes (measured: Style,
/// Parcel Area Label Style, Label Is Pinned, Name and Description).
pub const PARCEL_STYLE: &str = "ext_civil_parcel_style";
pub const PARCEL_AREA_LABEL_STYLE: &str = "ext_civil_parcel_area_label_style";
pub const PARCEL_PINNED: &str = "ext_civil_parcel_pinned";
pub const PARCEL_NAME_FIELD: &str = "ext_civil_parcel_name";
pub const PARCEL_DESCRIPTION: &str = "ext_civil_parcel_description";
pub const PARCEL_SHOW_TOOLTIPS: &str = "ext_civil_parcel_show_tooltips";
/// The Data row Parcel Number (measured: editable; a number another parcel
/// of the site has is refused).
pub const PARCEL_NUMBER_FIELD: &str = "ext_civil_parcel_number";

/// The Style row of a TIN, grid or volume surface (editable: the drawing's
/// surface styles).
pub const SURFACE_STYLE: &str = "ext_civil_surface_style";

/// The Style rows of an alignment and of a profile (editable: the drawing's
/// alignment and profile styles).
pub const ALIGNMENT_STYLE: &str = "ext_civil_alignment_style";
pub const PROFILE_STYLE: &str = "ext_civil_profile_style";

/// The drawing's styles of `kind` by name, sorted.
pub fn style_choices(document: &document::Document, kind: document::classes::aec::civil::CivilStyleKind) -> Vec<(String, Handle)> {
    let mut list = document::classes::aec::civil::civil_styles(document, kind);
    for style in &mut list {
        if style.0.is_empty() {
            style.0 = "Standard".into();
        }
    }
    list.sort_by_key(|s| s.0.to_lowercase());
    list
}

/// The drawing's surface styles by name, sorted: the `AECC_SURFACE_STYLE`
/// objects listed in the styles' collection (whose class is the same, but
/// whose owner is the style tree).
pub fn surface_style_choices(document: &document::Document) -> Vec<(String, Handle)> {
    let is_style = |o: &ToolsetObject| o.dxf_name == "AECC_SURFACE_STYLE";
    let mut list: Vec<(String, Handle)> = document
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            ObjectType::Civil(a) if is_style(a) && object_arch(document, a.owner.value()).is_some_and(is_style) => {
                Some((a.decode().strings.into_iter().next().filter(|s| !s.is_empty()).unwrap_or_else(|| "Standard".into()), *h))
            }
            _ => None,
        })
        .collect();
    list.sort_by_key(|s| s.0.to_lowercase());
    list
}

/// Whether `entity` is a parcel (a site's face, not the site itself).
pub fn is_parcel(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(e) if matches!(&e.data, ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL" && a.parcel_site().is_some()))
}

/// A parcel's Properties sections, as the palette shows them (measured):
/// Information (Style, Parcel Area Label Style, Label Is Pinned, Name,
/// Description) and Data (Parcel Site Name and Parcel Area read only;
/// Parcel Perimeter shows an editor but does not take a value, so it is
/// read only here too; Parcel Number, Parcel Address and Parcel Tax ID).
fn parcel_sections(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::ro_prop;
    use crate::entities::object::{PropSection, PropValue, Property};
    let h = Handle::new(handle);
    let Some(p) = document::classes::aec::civil::parcel_properties(document, h) else { return Vec::new() };
    let info = document::classes::aec::civil::parcel_info(document, h).unwrap_or_default();
    let choices = document::classes::aec::civil::parcel_style_choices(document, "AeccCreateParcelFromObjects");
    let choice = |list: &[(String, Handle)], current: Handle| {
        let mut options: Vec<String> = list.iter().map(|s| s.0.clone()).collect();
        options.sort_by_key(|o| o.to_lowercase());
        let selected = list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default();
        PropValue::Choice { selected, options }
    };
    let row = |label: &str, field: &'static str, value: PropValue| Property { label: crate::t!(label).into_owned(), field, value };
    let name = document::classes::aec::civil::parcel_name(document, h).unwrap_or_default();
    let information = vec![
        row("Style", PARCEL_STYLE, choice(&choices.parcel_styles, p.style)),
        row("Parcel Area Label Style", PARCEL_AREA_LABEL_STYLE, choice(&choices.area_label_styles, p.area_label_style)),
        row("Label Is Pinned", PARCEL_PINNED, PropValue::Choice { selected: if p.pinned { "True" } else { "False" }.into(), options: vec!["False".into(), "True".into()] }),
        row("Name", PARCEL_NAME_FIELD, PropValue::PlainText(name)),
        row("Description", PARCEL_DESCRIPTION, PropValue::PlainText(p.description)),
        row("Show Tooltips", PARCEL_SHOW_TOOLTIPS, PropValue::Choice { selected: crate::t!(if p.show_tooltips { "Yes" } else { "No" }).into_owned(), options: vec![crate::t!("Yes").into_owned(), crate::t!("No").into_owned()] }),
    ];
    let site = data.parcel_site().and_then(|s| match document.get_entity(Handle::new(s)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.face_name().map(|n| n.0),
            _ => None,
        },
        _ => None,
    });
    let (area_unit, length_unit) = match document.header.insertion_units {
        6 => ("sq.m", "m"),
        2 => ("sq.ft", "'"),
        _ => ("", ""),
    };
    let (area, perimeter) = parcel_measures(data, document).unwrap_or_default();
    // The drawing's area and distance precisions (measured: 4 and 1 show
    // 40000.0000sq.m and 800.0m).
    let precision = document::classes::aec::civil::ambient_precision(document);
    let (area_places, length_places) = (precision.area.map_or(2, |p| p as usize), precision.distance.map_or(3, |p| p as usize));
    let number = data.parcel_face().map(|f| f.0).or_else(|| data.parcel_entries().map(|e| e.0)).unwrap_or_default();
    let text = |label: &str, field: &'static str, value: String| row(label, field, PropValue::PlainText(value));
    let mut data_rows = vec![
        ro_prop(crate::t!("Parcel Site Name").as_ref(), "ext_civil_parcel_site", site.unwrap_or_default()),
        ro_prop(crate::t!("Parcel Area").as_ref(), "ext_civil_parcel_area", format!("{area:.area_places$}{area_unit}")),
        ro_prop(crate::t!("Parcel Perimeter").as_ref(), "ext_civil_parcel_perimeter", format!("{perimeter:.length_places$}{length_unit}")),
        text("Parcel Number", PARCEL_NUMBER_FIELD, number.to_string()),
    ];
    // Measured: a parcel without an address or tax ID shows neither row.
    if let Some(a) = info.address {
        data_rows.push(text("Parcel Address", PARCEL_ADDRESS, a));
    }
    if let Some(t) = info.tax_id {
        data_rows.push(text("Parcel Tax ID", PARCEL_TAX_ID, t.to_string()));
    }
    vec![
        PropSection { title: crate::t!("Information").into_owned(), props: information },
        PropSection { title: crate::t!("Data").into_owned(), props: data_rows },
    ]
}

/// A parcel's area and perimeter from its site's topology: each face's
/// outer loop less its holes, arcs exact.
fn parcel_measures(data: &ToolsetEntity, document: &document::Document) -> Option<(f64, f64)> {
    let faces: Vec<i32> = match data.parcel_entries() {
        Some((_, parts)) => parts.into_iter().flat_map(|e| e.faces).collect(),
        None => vec![data.parcel_face()?.1],
    };
    let Some(EntityType::Extended(site)) = document.get_entity(Handle::new(data.parcel_site()?)) else { return None };
    let ExtendedEntityData::Civil(sa) = &site.data else { return None };
    let Some(ObjectType::Civil(o)) = document.objects.get(&Handle::new(sa.typed_handles().get(5)?.0)) else { return None };
    let t = o.topology()?;
    let (mut area, mut perimeter) = (0.0, 0.0);
    for f in faces {
        let mut areas = Vec::new();
        for run in t.face_boundary(f) {
            let (mut a, mut len) = (0.0, 0.0);
            for w in run.windows(2) {
                let ((p, bulge), (q, _)) = (w[0], w[1]);
                a += (p.x * q.y - q.x * p.y) / 2.0;
                let chord = ((q.x - p.x).powi(2) + (q.y - p.y).powi(2)).sqrt();
                if bulge.abs() < 1e-12 {
                    len += chord;
                } else {
                    let sweep = 4.0 * bulge.abs().atan();
                    let r = chord / (2.0 * (sweep / 2.0).sin());
                    len += r * sweep;
                    a += bulge.signum() * r * r / 2.0 * (sweep - sweep.sin());
                }
            }
            areas.push(a.abs());
            perimeter += len;
        }
        let outer = areas.iter().cloned().fold(0.0, f64::max);
        area += outer - (areas.iter().sum::<f64>() - outer);
    }
    Some((area, perimeter))
}

/// The Properties fields of the style a surface has: the parts it shows in
/// plan and its contour intervals.
pub const SURFACE_STYLE_TRIANGLES: &str = "ext_civil_surface_style_triangles";
pub const SURFACE_STYLE_BORDER: &str = "ext_civil_surface_style_border";
pub const SURFACE_STYLE_CONTOURS: &str = "ext_civil_surface_style_contours";
pub const SURFACE_MINOR_INTERVAL: &str = "ext_civil_surface_minor_interval";
pub const SURFACE_MAJOR_INTERVAL: &str = "ext_civil_surface_major_interval";

/// The plan components of a surface style a Properties field shows or hides.
pub fn surface_style_parts(field: &str) -> &'static [usize] {
    match field {
        SURFACE_STYLE_TRIANGLES => &[SURFACE_TRIANGLES],
        SURFACE_STYLE_BORDER => &[SURFACE_BOUNDARY],
        SURFACE_STYLE_CONTOURS => &[SURFACE_MAJOR_CONTOUR, SURFACE_MINOR_CONTOUR],
        _ => &[],
    }
}

/// `(minor, major)` contour intervals of the surface style `style`.
pub fn surface_style_intervals(doc: &document::Document, style: Handle) -> Option<(f64, f64)> {
    object_arch(doc, style.value())?.surface_contour_intervals()
}

/// Whether the surface style `style` shows component `part` in plan.
pub fn surface_style_shows(doc: &document::Document, style: Handle, part: usize) -> bool {
    let parts = object_arch(doc, style.value()).map(|o| o.display_components(|h| doc.layers.iter().any(|l| l.handle.value() == h)));
    parts.is_some_and(|p| p.get(part).is_some_and(|c| c.visible))
}

/// The entry of the Style row that gives a surface a copy of its style.
pub fn new_surface_style_entry() -> String {
    crate::t!("<Copy of this style for this surface>").into_owned()
}

/// The rows of a surface's style under its Style row: the style's parts in
/// plan and contour intervals (every surface with the style follows a change).
fn surface_style_rows(document: &document::Document, surface: u64) -> Vec<crate::entities::object::Property> {
    use crate::entities::object::{PropValue, Property};
    let Some(style) = document::classes::aec::civil::surface_style(document, Handle::new(surface)) else { return Vec::new() };
    let row = |label: &str, field: &'static str, value: PropValue| Property { label: crate::t!(label).into_owned(), field, value };
    let mut rows = Vec::new();
    let parts = object_arch(document, style.value()).map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h))).unwrap_or_default();
    for (label, field) in [("Triangles", SURFACE_STYLE_TRIANGLES), ("Border", SURFACE_STYLE_BORDER), ("Contours", SURFACE_STYLE_CONTOURS)] {
        let shown = surface_style_parts(field).iter().any(|i| parts.get(*i).is_some_and(|c| c.visible));
        rows.push(row(label, field, PropValue::Choice { selected: crate::t!(if shown { "Yes" } else { "No" }).into_owned(), options: vec![crate::t!("Yes").into_owned(), crate::t!("No").into_owned()] }));
    }
    if let Some((minor, major)) = surface_style_intervals(document, style) {
        rows.push(crate::entities::common::edit_prop(crate::t!("Minor contour interval").as_ref(), SURFACE_MINOR_INTERVAL, minor));
        rows.push(crate::entities::common::edit_prop(crate::t!("Major contour interval").as_ref(), SURFACE_MAJOR_INTERVAL, major));
    }
    rows
}

/// Number, name, description and position of a selected COGO point.
pub fn properties(entity: &EntityType, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::ro_prop;
    let EntityType::Extended(e) = entity else { return Vec::new() };
    let ExtendedEntityData::Civil(data) = &e.data else { return Vec::new() };
    if data.dxf_name == "AECC_PARCEL" && data.parcel_site().is_some() {
        return parcel_sections(data, e.common.handle.value(), document);
    }
    let Some(point) = cogo_point_of(data, document) else { return other_properties(data, e.common.handle.value(), document) };
    // The styles the point draws with: its group's, or its own.
    let (point_style, label_style) = point_styles(&point, document);
    let style_name = |h: u64| {
        object_arch(document, h)
            .filter(|_| h != 0)
            .map(|o| o.decode().strings.into_iter().next().filter(|s| !s.is_empty()).unwrap_or_else(|| "Standard".into()))
            .unwrap_or_default()
    };
    vec![crate::entities::object::PropSection {
        title: crate::t!("Class").into_owned(),
        props: vec![
            ro_prop(crate::t!("Point Number").as_ref(), "ext_civil_point_number", point.number.to_string()),
            crate::entities::object::Property {
                label: crate::t!("Name").into_owned(),
                field: COGO_POINT_NAME,
                value: crate::entities::object::PropValue::PlainText(point.name.clone().unwrap_or_default()),
            },
            ro_prop(crate::t!("Description").as_ref(), "ext_civil_description", point.description.clone().unwrap_or_default()),
            ro_prop(crate::t!("Point Style").as_ref(), "ext_civil_point_style", style_name(point_style)),
            ro_prop(crate::t!("Point Label Style").as_ref(), "ext_civil_point_label_style", style_name(label_style)),
            ro_prop(crate::t!("Easting").as_ref(), "ext_civil_easting", format!("{:.4}", point.position.x)),
            ro_prop(crate::t!("Northing").as_ref(), "ext_civil_northing", format!("{:.4}", point.position.y)),
            ro_prop(
                crate::t!("Elevation").as_ref(),
                "ext_civil_elevation",
                if has_elevation(point.position.z) { format!("{:.4}", point.position.z) } else { String::new() },
            ),
        ],
    }]
}

/// Read-only rows of the civil records the codec names: sample lines, view frames, match
/// lines, survey figures and networks, superelevation views.
fn other_properties(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::ro_prop;
    // The name of the civil record `h` (its third text, an alignment's fourth).
    let name_of = |h: u64| match document.get_entity(Handle::new(h)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.alignment_name().or_else(|| a.decode().strings.get(2).cloned()).unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let row = |label: &str, field: &'static str, value: String| ro_prop(crate::t!(label).as_ref(), field, value);
    // The Style row of an object of `kind`; none when its style is not read.
    let style_row = |field: &'static str, kind: c3d::CivilStyleKind, current: Option<Handle>| {
        current.map(|current| {
            let list = style_choices(document, kind);
            crate::entities::object::Property {
                label: crate::t!("Style").into_owned(),
                field,
                value: crate::entities::object::PropValue::Choice {
                    selected: list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default(),
                    options: list.into_iter().map(|s| s.0).collect(),
                },
            }
        })
    };
    let rows = match data.dxf_name.as_str() {
        "AECC_ALIGNMENT" => [row("Name", "ext_civil_name", data.alignment_name().unwrap_or_default())]
            .into_iter()
            .chain(style_row(ALIGNMENT_STYLE, c3d::CivilStyleKind::Alignment, c3d::alignment_style(document, Handle::new(handle))))
            .collect(),
        "AECC_PROFILE" => [row("Name", "ext_civil_name", data.profile_name().unwrap_or_default())]
            .into_iter()
            .chain(style_row(PROFILE_STYLE, c3d::CivilStyleKind::Profile, c3d::profile_style(document, Handle::new(handle))))
            .collect(),
        "AECC_SAMPLE_LINE" => vec![
            row("Name", "ext_civil_name", data.decode().strings.get(2).cloned().unwrap_or_default()),
            row("Station", "ext_civil_station", data.sample_line_station().map(|s| format!("{s:.3}")).unwrap_or_default()),
        ],
        "AECC_VIEWFRAME" => match data.view_frame() {
            Some(f) => vec![
                row("Name", "ext_civil_name", f.name),
                row("Match line before", "ext_civil_before", name_of(f.match_line_before)),
                row("Match line after", "ext_civil_after", name_of(f.match_line_after)),
            ],
            None => Vec::new(),
        },
        "AECC_MATCHLINE" => match data.match_line() {
            Some(m) => vec![
                row("Name", "ext_civil_name", m.name),
                row("View frame before", "ext_civil_before", name_of(m.view_frame_before)),
                row("View frame after", "ext_civil_after", name_of(m.view_frame_after)),
            ],
            None => Vec::new(),
        },
        "AECC_SVFIGURE" => match data.survey_figure() {
            Some(f) => vec![row("Name", "ext_civil_name", f.name), row("Site", "ext_civil_site", f.site)],
            None => Vec::new(),
        },
        // A surface's name and description; a grid's spacing, orientation
        // and size; a volume surface's base and comparison.
        "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE" => {
            let strings = data.decode().strings;
            let name = data.surface_name().unwrap_or_default();
            let description = strings.iter().position(|s| *s == name).and_then(|k| strings.get(k + 1)).cloned().unwrap_or_default();
            let mut rows = vec![row("Name", "ext_civil_name", name), row("Description", "ext_civil_description", description)];
            if let Some(current) = c3d::surface_style(document, Handle::new(handle)) {
                let list = surface_style_choices(document);
                let copy = (new_surface_style_entry(), current);
                rows.push(crate::entities::object::Property {
                    label: crate::t!("Style").into_owned(),
                    field: SURFACE_STYLE,
                    value: crate::entities::object::PropValue::Choice {
                        selected: list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default(),
                        options: list.into_iter().chain([copy]).map(|s| s.0).collect(),
                    },
                });
            }
            rows.extend(surface_style_rows(document, handle));
            if let Some(g) = grid_surface(data) {
                rows.push(row("Grid X-spacing", "ext_civil_grid_x", format!("{:.3}", g.spacing.x)));
                rows.push(row("Grid Y-spacing", "ext_civil_grid_y", format!("{:.3}", g.spacing.y)));
                rows.push(row("Orientation", "ext_civil_grid_orientation", format!("{:.4}", g.orientation.to_degrees())));
                rows.push(row("Columns", "ext_civil_grid_columns", g.columns.len().to_string()));
                rows.push(row("Rows", "ext_civil_grid_rows", g.rows.to_string()));
                if let Some((lo, hi)) = g.elevation_range() {
                    rows.push(row("Minimum elevation", "ext_civil_min_elevation", format!("{lo:.3}")));
                    rows.push(row("Maximum elevation", "ext_civil_max_elevation", format!("{hi:.3}")));
                }
            }
            let volume = data.tin_definitions().and_then(|(d, _)| d.into_iter().find(|d| matches!(d.operation, document::classes::aec::civil::TinOperation::TinVolume { .. } | document::classes::aec::civil::TinOperation::GridVolume { .. })));
            if let Some(d) = volume {
                rows.push(row("Base Surface", "ext_civil_base_surface", d.sources.get(1).map(|h| surface_name_of(document, *h)).unwrap_or_default()));
                rows.push(row("Comparison Surface", "ext_civil_comparison_surface", d.sources.first().map(|h| surface_name_of(document, *h)).unwrap_or_default()));
                let (cut_factor, fill_factor) = match d.operation {
                    document::classes::aec::civil::TinOperation::TinVolume { cut_factor, fill_factor } | document::classes::aec::civil::TinOperation::GridVolume { cut_factor, fill_factor, .. } => (cut_factor, fill_factor),
                    _ => (1.0, 1.0),
                };
                rows.push(row("Cut Factor", "ext_civil_cut_factor", format!("{cut_factor:.3}")));
                rows.push(row("Fill Factor", "ext_civil_fill_factor", format!("{fill_factor:.3}")));
                if let Some(surface) = surface_tin(data) {
                    // Adjusted by the factors.
                    let report = ocs_tin::volume::volume_report(surface.visible_triangles().map(|t| t.map(engine_point)));
                    let (cut, fill) = (report.cut * cut_factor, report.fill * fill_factor);
                    rows.push(row("Cut volume", "ext_civil_cut_volume", format!("{cut:.3}")));
                    rows.push(row("Fill volume", "ext_civil_fill_volume", format!("{fill:.3}")));
                    rows.push(row("Net volume", "ext_civil_net_volume", format!("{:.3}", fill - cut)));
                    let (cut_area, fill_area, total_area) = (report.cut_area, report.fill_area, report.area);
                    rows.push(row("Cut area", "ext_civil_cut_area", format!("{cut_area:.3}")));
                    rows.push(row("Fill area", "ext_civil_fill_area", format!("{fill_area:.3}")));
                    rows.push(row("Total area", "ext_civil_total_area", format!("{total_area:.3}")));
                }
            }
            rows
        }
        // A pipe's ends and plan length, and its slope, which edits: the
        // fall from start to end over the plan length, as the palette reads
        // it (a pipe 2 % down toward its end shows 2.00%).
        "AECC_PIPE" => match data.pipe_ends() {
            Some((a, b)) => {
                let plan = (b.x - a.x).hypot(b.y - a.y);
                let mut rows = vec![
                    row("Start Point", "ext_civil_pipe_start", format!("{:.3}, {:.3}, {:.3}", a.x, a.y, a.z)),
                    row("End Point", "ext_civil_pipe_end", format!("{:.3}, {:.3}, {:.3}", b.x, b.y, b.z)),
                    row("Length", "ext_civil_pipe_length", format!("{plan:.3}")),
                ];
                if let Some((family, size)) = pipe_part_size(data, document) {
                    rows.push(crate::entities::object::Property {
                        label: crate::t!("Part Size").into_owned(),
                        field: PIPE_PART_SIZE,
                        value: crate::entities::object::PropValue::Choice {
                            selected: size,
                            options: {
                                // By size, as the catalog lists them.
                                let mut sizes: Vec<String> = c3d::network_pipe_sizes(family).into_iter().map(String::from).collect();
                                let number = |s: &String| s.split(|c: char| !c.is_ascii_digit() && c != '.').find(|t| !t.is_empty()).and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
                                sizes.sort_by(|a, b| number(a).total_cmp(&number(b)).then_with(|| a.cmp(b)));
                                sizes
                            },
                        },
                    });
                }
                if plan > 0.0 {
                    rows.push(crate::entities::object::Property {
                        label: crate::t!("Slope").into_owned(),
                        field: PIPE_SLOPE,
                        value: crate::entities::object::PropValue::PlainText(format!("{:.2}%", (a.z - b.z) / plan * 100.0)),
                    });
                }
                rows
            }
            None => Vec::new(),
        },
        "AECC_STRUCTURE" => data
            .structure_position()
            .map(|p| {
                let edit = |label: &str, field: &'static str, v: f64| crate::entities::object::Property {
                    label: crate::t!(label).into_owned(),
                    field,
                    value: crate::entities::object::PropValue::PlainText(format!("{v:.3}")),
                };
                let mut rows = vec![edit("Easting", STRUCTURE_EASTING, p.x), edit("Northing", STRUCTURE_NORTHING, p.y), edit("Elevation", STRUCTURE_ELEVATION, p.z)];
                // The size fields of its catalog family: a listed field is a
                // choice of the catalog's values, a ranged one is typed.
                if let Some((family, values)) = structure_part_size(data, document) {
                    for (code, choice) in c3d::network_structure_size_fields(&family) {
                        let (Some(&(_, field, label)), Some(&(_, value))) =
                            (STRUCTURE_SIZE_FIELDS.iter().find(|f| f.0 == code), values.iter().find(|v| v.0 == code))
                        else {
                            continue;
                        };
                        let value = match choice {
                            c3d::StructureSizeChoice::List(list) => crate::entities::object::PropValue::Choice {
                                selected: format!("{value}"),
                                options: list.iter().map(|v| format!("{v}")).collect(),
                            },
                            // A ranged height follows the structure's rim and
                            // sump, not its catalog size.
                            c3d::StructureSizeChoice::Range(..) => crate::entities::object::PropValue::ReadOnly(format!("{value}")),
                        };
                        rows.push(crate::entities::object::Property { label: label.to_string(), field, value });
                    }
                }
                rows
            })
            .unwrap_or_default(),
        "AECC_CATCHMENT" | "AECC_INTERSECTION" | "AECC_MASSHAULLINE" => vec![row("Name", "ext_civil_name", data.decode().strings.get(2).cloned().unwrap_or_default())],
        "AECC_SVNETWORK" => data.survey_network_name().map(|n| vec![row("Name", "ext_civil_name", n)]).unwrap_or_default(),
        "AECC_SUPERELEVATION_DIAGRAM_VIEW" => match data.superelevation_view() {
            Some(v) => vec![row("Name", "ext_civil_name", v.name), row("Alignment", "ext_civil_alignment", name_of(v.alignment))],
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    if rows.is_empty() {
        return Vec::new();
    }
    vec![crate::entities::object::PropSection { title: crate::t!("Class").into_owned(), props: rows }]
}

fn surface_name_of(document: &document::Document, h: u64) -> String {
    match document.get_entity(Handle::new(h)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.surface_name().unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn shown_stations(alignment: Option<&ToolsetEntity>) -> impl Fn(f64) -> f64 {
    // Reading them solves the whole alignment, and every label asks.
    let equations = alignment.map(|a| cached(a, 0xC0Eu64 << 48, |a| Some(a.alignment_station_equations()))).unwrap_or_default();
    move |raw| display_station(&equations, raw)
}

/// The alignment among `handles`.
fn alignment_among<'a>(document: &'a document::Document, handles: &[u64]) -> Option<&'a ToolsetEntity> {
    handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment))
}

fn line(out: &mut Decoded, points: Vec<[f64; 3]>) {
    out.polylines.push(ProxyPolyline {
        points: Arc::new(points),
        style: ProxyStyle::default(),
    });
}

/// A label style as drawn: its layer, text components and tick blocks.
struct LabelStyle {
    layer: Option<u32>,
    components: Vec<LabelText>,
    /// The text color of each component (by block when the style leaves it to the
    /// defaults; none at all for a style drawn component by component).
    colors: Vec<ProxyColor>,
    /// `(block record handle, plotted size)` of each tick component.
    ticks: Vec<(u64, f64)>,
    /// `(plotted length, angle to the anchor's direction)` of each line
    /// component.
    lines: Vec<(f64, f64)>,
    /// Shown line components, whether or not their length is read.
    shown_lines: usize,
    /// The font of the style's own text style; none: the drawing's
    /// Standard (`label_font`).
    font: Option<String>,
}

/// A label's own line components draw on the label's layer.
fn label_line_style(layer: Option<u32>) -> ProxyStyle {
    ProxyStyle {
        layer,
        color: ProxyColor::ByLayer,
        linetype: LT_BYLAYER,
        ..ProxyStyle::default()
    }
}

/// Lines of a tick block placed at `at`, turned by `angle` and scaled to
/// `size` drawing units, on the label's layer.
fn tick(out: &mut Decoded, document: &document::Document, layer: Option<u32>, block: u64, at: Vector2, angle: f64, size: f64) {
    let Some(record) = document.block_records.iter().find(|b| b.handle.value() == block) else {
        return;
    };
    // The tick block is scaled so its larger extent is `size`.
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    let mut grow = |x: f64, y: f64, r: f64| {
        low = [low[0].min(x - r), low[1].min(y - r)];
        high = [high[0].max(x + r), high[1].max(y + r)];
    };
    for entity in document.entities_in_block(&record.name) {
        match entity {
            EntityType::Line(l) => {
                grow(l.start.x, l.start.y, 0.0);
                grow(l.end.x, l.end.y, 0.0);
            }
            EntityType::Circle(c) => grow(c.center.x, c.center.y, c.radius),
            EntityType::LwPolyline(p) => p.vertices.iter().for_each(|v| grow(v.location.x, v.location.y, 0.0)),
            _ => {}
        }
    }
    let extent = (high[0] - low[0]).max(high[1] - low[1]);
    let size = if extent > 1e-12 { size / extent } else { size };
    let (sin, cos) = angle.sin_cos();
    let place = |x: f64, y: f64| [at.x + (x * cos - y * sin) * size, at.y + (x * sin + y * cos) * size, 0.0];
    let style = label_line_style(layer);
    for entity in document.entities_in_block(&record.name) {
        let points = match entity {
            EntityType::Line(l) => vec![place(l.start.x, l.start.y), place(l.end.x, l.end.y)],
            EntityType::Circle(c) => (0..=64)
                .map(|i| {
                    let a = i as f64 / 64.0 * std::f64::consts::TAU;
                    place(c.center.x + c.radius * a.cos(), c.center.y + c.radius * a.sin())
                })
                .collect(),
            EntityType::LwPolyline(p) => {
                let mut points: Vec<[f64; 3]> = p.vertices.iter().map(|v| place(v.location.x, v.location.y)).collect();
                if p.is_closed {
                    if let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                }
                points
            }
            _ => continue,
        };
        styled(out, Some(style), points);
    }
}

fn object_arch(document: &document::Document, handle: u64) -> Option<&ToolsetObject> {
    match document.objects.get(&Handle::new(handle))? {
        ObjectType::Civil(object) => Some(object),
        _ => None,
    }
}

/// Collector style among `handles`: its first reference is the label layer,
/// the rest its components.
fn label_style(document: &document::Document, handles: &[u64]) -> Option<LabelStyle> {
    let style = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE")?;
    Some(collector(document, style))
}

fn collector(document: &document::Document, style: &ToolsetObject) -> LabelStyle {
    let handles = style.decode().handles;
    // Layer 0 draws on the labelled object's layer, as in `component`.
    let layer = handles.iter().find_map(|h| {
        document
            .layers
            .iter()
            .position(|layer| layer.handle.value() == *h)
            .map(|i| (i as u32, document.layers.iter().nth(i).is_some_and(|l| l.name == "0")))
    }).and_then(|(i, zero)| (!zero).then_some(i));
    let mut seen = Vec::new();
    let components = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| {
            let o = object_arch(document, *h)?;
            let color = match o.label_text_component().and_then(|c| c.text_color) {
                Some(document::types::Color::Index(i)) => ProxyColor::Aci(i),
                Some(document::types::Color::Rgb { r, g, b }) => ProxyColor::Rgb(r, g, b),
                Some(document::types::Color::ByLayer) => ProxyColor::ByLayer,
                _ => ProxyColor::ByBlock,
            };
            Some((o.label_text()?, color))
        })
        .collect::<Vec<_>>();
    // A component whose height is not read takes its sibling's.
    let sibling = components.iter().find_map(|c| c.0.height);
    let (components, colors): (Vec<LabelText>, Vec<ProxyColor>) = components
        .into_iter()
        .filter(|c| c.0.visible)
        .map(|(mut c, color)| {
            c.height = c.height.or(sibling);
            (c, color)
        })
        .unzip();
    let mut seen = Vec::new();
    let ticks = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h)?.label_tick())
        .collect();
    let mut seen = Vec::new();
    let lines = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h).filter(|o| o.label_component_visible())?.label_line())
        .collect();
    let mut seen = Vec::new();
    let shown_lines = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h))
        .filter(|o| o.dxf_name == "AECC_LABEL_RADIAL_LINE_STYLE" && o.label_component_visible())
        .count();
    // The style's text style, when it names one.
    let font = handles.iter().find_map(|h| document.text_styles.iter().find(|s| s.handle.value() == *h)).map(|s| s.font_file.clone());
    LabelStyle { layer, components, colors, ticks, lines, shown_lines, font }
}

/// Stroke font of Civil 3D label text: the drawing's Standard text style
/// font.
// ponytail: every component here uses Standard; read each text component's
// own style once its reference is decoded.
fn label_font(document: &document::Document) -> String {
    document
        .text_styles
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case("Standard"))
        .map(|s| s.font_file.clone())
        .unwrap_or_default()
}

/// Drawing units per plotted unit. Civil 3D stores plotted sizes in the
/// drawing's unit (0.0025 = 2.5 mm in a metre drawing), so the drawing scale
/// is the ratio the current annotation scale is named after; a metre
/// drawing's "1:1000" is often stored converted as 1 = 1.
pub fn drawing_scale(document: &document::Document) -> f64 {
    let header = &document.header;
    header
        .current_annotation_scale
        .split_once([':', '/'])
        .and_then(|(paper, drawing)| {
            let (paper, drawing) = (paper.trim().parse::<f64>().ok()?, drawing.trim().parse::<f64>().ok()?);
            (paper > 0.0 && drawing > 0.0).then(|| drawing / paper)
        })
        .or_else(|| (header.annotation_scale_value > 1e-9).then(|| 1.0 / header.annotation_scale_value))
        .unwrap_or(1.0)
}

/// Label text without its MTEXT formatting: braces and `\X...;` codes
/// go, `\{`, `\}` and `\\` stay as the character.
fn unformatted(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some(e @ ('{' | '}' | '\\')) => out.push(e),
                // `\U+015E`: a character by its code point.
                Some('U') if chars.clone().next() == Some('+') => {
                    chars.next();
                    let hex: String = chars.by_ref().take(4).collect();
                    out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                }
                Some('f' | 'F' | 'H' | 'W' | 'Q' | 'T' | 'A' | 'C' | 'c' | 'p') => {
                    chars.by_ref().find(|c| *c == ';');
                }
                _ => {}
            },
            _ => out.push(c),
        }
    }
    out
}

/// A component's lines with every field filled from `value`; `None` when a
/// field has no value for this label.
fn component_lines(component: &LabelText, value: &dyn Fn(u32, &[u32]) -> Option<String>) -> Option<Vec<String>> {
    written_lines(&component.content, value)
}

fn written_lines(content: &[LabelPart], value: &dyn Fn(u32, &[u32]) -> Option<String>) -> Option<Vec<String>> {
    let mut lines = vec![String::new()];
    for part in content {
        match part {
            LabelPart::Text(text) => lines.last_mut().unwrap().push_str(&unformatted(text)),
            LabelPart::NewLine => lines.push(String::new()),
            LabelPart::Field { property, options } => {
                lines.last_mut().unwrap().push_str(&value(*property, options)?)
            }
        }
    }
    Some(lines)
}

/// Angle past which label text is turned around to stay readable: text
/// reading between it and half a turn further reads the other way.
// ponytail: 110°, the value in this drawing's label styles; read each
// style's own once its field is decoded.
const READABILITY_BIAS: f64 = 110.0 * std::f64::consts::PI / 180.0;

/// MTEXT line spacing at the default factor, in text heights.
const LINE_SPACING: f64 = 5.0 / 3.0;

/// Place a label's text components at `anchor`, in the frame of the
/// anchor's direction `frame` (radians): each component sits at its offset
/// along and across that direction, turned by its own rotation, held by its
/// attachment point and border gap, and turned around when it would read
/// upside down.
fn place(
    out: &mut Decoded,
    document: &document::Document,
    style: &LabelStyle,
    anchor: Vector2,
    frame: f64,
    value: &dyn Fn(u32, &[u32]) -> Option<String>,
) {
    let scale = drawing_scale(document);
    let (fs, fc) = frame.sin_cos();
    // A label on its own layer is a block on that layer: a ByBlock component
    // takes the layer's colour, not the labelled object's (measured: a COGO
    // point's ByBlock elevation draws in its label layer's colour, like its
    // ByLayer number).
    let by_block = if style.layer.is_some() { ProxyColor::ByLayer } else { ProxyColor::ByBlock };
    for (k, component) in style.components.iter().enumerate() {
        let Some(lines) = component_lines(component, value) else {
            continue;
        };
        let lines: Vec<String> = lines.into_iter().map(|l| l.trim_end().to_string()).filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let height = component.height.unwrap_or(DEFAULT_PLOTTED_HEIGHT) * scale;
        let (x, y) = (component.x_offset * scale, component.y_offset * scale);
        let mut at = anchor + Vector2::new(x * fc - y * fs, x * fs + y * fc);
        let mut angle = frame + component.rotation;
        // Fractions of the text box: 0 left / bottom, 1 right / top.
        let column = f64::from(component.attachment % 3) * 0.5;
        let row = 1.0 - f64::from(component.attachment / 3) * 0.5;
        let gap = component.gap * scale;
        let (u, v) = (Vector2::new(angle.cos(), angle.sin()), Vector2::new(-angle.sin(), angle.cos()));
        at = at + u * (gap * (1.0 - 2.0 * column)) + v * (gap * (1.0 - 2.0 * row));
        let (mut column, mut row) = (column, row);
        let reading = angle.rem_euclid(std::f64::consts::TAU);
        if reading > READABILITY_BIAS && reading <= READABILITY_BIAS + std::f64::consts::PI {
            // Same box, read from the other end.
            angle += std::f64::consts::PI;
            column = 1.0 - column;
            row = 1.0 - row;
        }
        let v = Vector2::new(-angle.sin(), angle.cos());
        let spacing = height * LINE_SPACING;
        let block = height + spacing * (lines.len() - 1) as f64;
        // Each line hangs from its own top; the block's top is where the
        // attachment point puts it.
        let top = at + v * (block * (1.0 - row));
        for (i, line_text) in lines.into_iter().enumerate() {
            let p = top - v * (spacing * i as f64);
            out.texts.push(ProxyText {
                position: [p.x, p.y, 0.0],
                height,
                rotation: angle,
                width_factor: 1.0,
                oblique: 0.0,
                text: line_text,
                font: style.font.clone().unwrap_or_else(|| label_font(document)),
                typeface: None,
                style: ProxyStyle {
                    layer: style.layer,
                    color: match style.colors.get(k).copied().unwrap_or(ProxyColor::ByBlock) {
                        ProxyColor::ByBlock => by_block,
                        color => color,
                    },
                    ..ProxyStyle::default()
                },
                align: [column, 1.0],
            });
        }
    }
}

/// The civil record an object holds, `None` for every other object.
pub fn civil_data(entity: &document::EntityType) -> Option<&ToolsetEntity> {
    let document::EntityType::Extended(entity) = entity else { return None };
    let ExtendedEntityData::Civil(data) = &entity.data else { return None };
    Some(data)
}

pub(crate) fn arch_of(document: &document::Document, handle: u64, kind: CivilKind) -> Option<&ToolsetEntity> {
    let EntityType::Extended(entity) = document.get_entity(Handle::new(handle))? else {
        return None;
    };
    let ExtendedEntityData::Civil(data) = &entity.data else {
        return None;
    };
    (data.civil_kind() == Some(kind)).then_some(data)
}

/// Millimetres in one unit a part definition field names.
fn part_unit_mm(unit: &str) -> Option<f64> {
    Some(match unit.trim().to_ascii_lowercase().as_str() {
        "mm" => 1.0,
        "cm" => 10.0,
        "m" => 1000.0,
        "inch" | "in" => 25.4,
        "ft" | "foot" | "feet" => 304.8,
        _ => return None,
    })
}

/// Number fields of the part definition among `handles`, by context name,
/// in drawing units where the field has a unit.
fn part_size(document: &document::Document, handles: &[u64]) -> std::collections::HashMap<String, f64> {
    let drawing_mm = crate::entities::units::insunits_to_mm(document.header.insertion_units);
    handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_NETWORK_PART_DEF")
        .map(|part| {
            part.network_part_fields()
                .into_iter()
                .filter_map(|f| {
                    let value = match (part_unit_mm(&f.unit), drawing_mm) {
                        (Some(unit), Some(drawing)) => f.value * unit / drawing,
                        (None, _) if f.unit.is_empty() => f.value,
                        // ponytail: a unitless drawing keeps the part's own
                        // numbers; set INSUNITS to scale them.
                        _ => f.value,
                    };
                    Some((f.context, value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Where a structure stands in plan, for cutting the pipes that enter it.
#[derive(Clone, Copy)]
enum Footprint {
    /// A cylinder: insertion point and half its bounding diameter.
    Circle(Vector2, f64),
    /// Any other part: the extents its cached preview records.
    // ponytail: extents are axis-aligned, so a rotated box structure cuts
    // its pipes short of its walls; decode the part's rotation to fit them.
    Box(Vector2, Vector2),
}

impl Footprint {
    fn contains(&self, p: Vector2) -> bool {
        match *self {
            Footprint::Circle(c, r) => p.distance(&c) < r - 1e-9,
            Footprint::Box(lo, hi) => p.x > lo.x + 1e-9 && p.x < hi.x - 1e-9 && p.y > lo.y + 1e-9 && p.y < hi.y - 1e-9,
        }
    }

    /// Parameters along `a + t d` where the segment is inside, if any.
    fn inside(&self, a: Vector2, d: Vector2) -> Option<(f64, f64)> {
        match *self {
            Footprint::Circle(c, r) => {
                let len2 = d.x * d.x + d.y * d.y;
                let f = a - c;
                let bq = f.x * d.x + f.y * d.y;
                let disc = bq * bq - len2 * (f.x * f.x + f.y * f.y - r * r);
                (disc > 0.0).then(|| ((-bq - disc.sqrt()) / len2, (-bq + disc.sqrt()) / len2))
            }
            Footprint::Box(lo, hi) => {
                let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
                for (p, dv, l, h) in [(a.x, d.x, lo.x, hi.x), (a.y, d.y, lo.y, hi.y)] {
                    if dv.abs() < 1e-15 {
                        if p <= l || p >= h {
                            return None;
                        }
                    } else {
                        let (u, v) = ((l - p) / dv, (h - p) / dv);
                        t0 = t0.max(u.min(v));
                        t1 = t1.min(u.max(v));
                    }
                }
                (t1 > t0).then_some((t0, t1))
            }
        }
    }
}

/// The outline of a structure's barrel in plan, closed.
fn structure_outline(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<[f64; 3]>> {
    let [ring, _] = model::structure_stages(data, document)?.pop()?;
    let ring = ring.into_iter().next()?;
    Some(ring.iter().chain(ring.first()).map(|p| [p.x, p.y, 0.0]).collect())
}

fn structure_footprint(document: &document::Document, handle: u64) -> Option<Footprint> {
    let EntityType::Extended(entity) = document.get_entity(Handle::new(handle))? else {
        return None;
    };
    let ExtendedEntityData::Civil(data) = &entity.data else {
        return None;
    };
    let size = part_size(document, &data.decode().handles);
    match size.get("StructDiameter") {
        Some(&diameter) if diameter > 0.0 => {
            let at = data.structure_position()?;
            Some(Footprint::Circle(Vector2::new(at.x, at.y), diameter / 2.0))
        }
        _ => {
            let mut lo = Vector2::new(f64::INFINITY, f64::INFINITY);
            let mut hi = Vector2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
            let outline = if data.profiles.is_empty() { structure_outline(data, document) } else { None };
            let cached = data.profiles.iter().flatten().map(|p| [p.x, p.y]);
            for [x, y] in cached.chain(outline.iter().flatten().map(|p| [p[0], p[1]])) {
                lo = Vector2::new(lo.x.min(x), lo.y.min(y));
                hi = Vector2::new(hi.x.max(x), hi.y.max(y));
            }
            (lo.x < hi.x && lo.y < hi.y).then_some(Footprint::Box(lo, hi))
        }
    }
}

/// Structures a pipe connects to: each of its connectors points at the
/// structure's connector, which points at the structure. A connector's
/// handles end with its partner and its owner (after one null in Civil 3D
/// 2013 drawings, two from 2018).
fn pipe_structures(document: &document::Document, handles: &[u64]) -> Vec<Footprint> {
    let connector = |h: u64| {
        let EntityType::Extended(entity) = document.get_entity(Handle::new(h))? else {
            return None;
        };
        let ExtendedEntityData::Civil(data) = &entity.data else {
            return None;
        };
        (data.dxf_name == "AECC_NETWORK_PART_CONNECTOR").then(|| data.decode().handles)
    };
    handles
        .iter()
        .filter_map(|h| connector(*h))
        .filter_map(|own| {
            let partner = *own.get(own.len().checked_sub(2)?)?;
            (partner != 0).then_some(())?;
            connector(partner)?.last().copied()
        })
        .filter_map(|structure| structure_footprint(document, structure))
        .collect()
}

/// Parts of the segment `a`-`b` outside every footprint.
fn outside_footprints(a: Vector2, b: Vector2, footprints: &[Footprint]) -> Vec<(Vector2, Vector2)> {
    let d = b - a;
    if d.x * d.x + d.y * d.y <= 0.0 {
        return Vec::new();
    }
    let mut keep = vec![(0.0f64, 1.0f64)];
    for footprint in footprints {
        let Some((t0, t1)) = footprint.inside(a, d) else {
            continue;
        };
        keep = keep
            .into_iter()
            .flat_map(|(s, e)| {
                let mut parts = Vec::new();
                if t0 > s {
                    parts.push((s, t0.min(e)));
                }
                if t1 < e {
                    parts.push((t1.max(s), e));
                }
                parts.into_iter().filter(|(s, e)| e - s > 1e-9)
            })
            .collect();
    }
    keep.into_iter().map(|(s, e)| (a + d * s, a + d * e)).collect()
}

/// Pipe style components in plan, in the order the style class lists them.
const PIPE_CENTERLINE: usize = 0;
const PIPE_INSIDE_WALLS: usize = 1;
const PIPE_OUTSIDE_WALLS: usize = 2;
const PIPE_END_LINE: usize = 3;

/// A Civil 3D pipe in plan: centerline, inside and outside walls and end
/// lines, each styled by its pipe style, cut back where the pipe enters a
/// structure. `None` when its ends or size do not read.
fn pipe(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let (a3, b3) = data.pipe_ends()?;
    let (a, b) = (Vector2::new(a3.x, a3.y), Vector2::new(b3.x, b3.y));
    let handles = data.decode().handles;
    let u = unit2(b - a)?;
    let normal = Vector2::new(-u.y, u.x);
    let components = style_components(document, &handles, "AECC_PIPE_STYLE", ViewDirection::Plan);
    let structures = pipe_structures(document, &handles);
    let Some(section) = model::pipe_section(data, document) else {
        // A part definition whose sizes do not read: one line along the pipe, styled as
        // its walls (a style often hides the centerline).
        let style = component(document, components.as_deref(), PIPE_OUTSIDE_WALLS)
            .or_else(|| component(document, components.as_deref(), PIPE_CENTERLINE));
        for (p, q) in outside_footprints(a, b, &structures) {
            styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
        }
        return Some(());
    };
    let (outer, inner) = (section.outer.x * 2.0, section.inner.x * 2.0);
    let inside_any = |p: Vector2| structures.iter().any(|f| f.contains(p));
    let mut draw = |index: usize, offsets: &[f64]| {
        let style = component(document, components.as_deref(), index);
        for &o in offsets {
            for (p, q) in outside_footprints(a + normal * o, b + normal * o, &structures) {
                styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
            }
        }
    };
    draw(PIPE_CENTERLINE, &[0.0]);
    draw(PIPE_INSIDE_WALLS, &[inner / 2.0, -inner / 2.0]);
    draw(PIPE_OUTSIDE_WALLS, &[outer / 2.0, -outer / 2.0]);
    let style = component(document, components.as_deref(), PIPE_END_LINE);
    for end in [a, b] {
        if !inside_any(end) {
            let (p, q) = (end + normal * (outer / 2.0), end - normal * (outer / 2.0));
            styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
        }
    }
    Some(())
}

/// A structure without a drawn cache: its footprint in plan.
fn structure(handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let points = match structure_footprint(document, handle)? {
        Footprint::Circle(c, r) => (0..=48)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 48.0;
                [c.x + r * t.cos(), c.y + r * t.sin(), 0.0]
            })
            .collect(),
        Footprint::Box(lo, hi) => views::civil_of(document, handle)
            .and_then(|data| structure_outline(data, document))
            .unwrap_or_else(|| vec![[lo.x, lo.y, 0.0], [hi.x, lo.y, 0.0], [hi.x, hi.y, 0.0], [lo.x, hi.y, 0.0], [lo.x, lo.y, 0.0]]),
    };
    styled(out, Some(ProxyStyle::default()), points);
    Some(())
}

/// A pressure pipe without a drawn cache: its centerline, straight or curved.
fn pressure_pipe(data: &ToolsetEntity, out: &mut Decoded) -> Option<()> {
    let pipe = data.pressure_pipe()?;
    let (a, b) = (pipe.start, pipe.end);
    let points = match ocs_geom::geom2d::BulgeArc::from_bulge([a.x, a.y], [b.x, b.y], pipe.bulge) {
        Some(arc) => {
            let n = ((arc.sweep.abs() / std::f64::consts::TAU * 64.0).ceil() as usize).max(2);
            (0..=n)
                .map(|k| {
                    let f = k as f64 / n as f64;
                    let t = arc.start_angle + arc.sweep * f;
                    [arc.center[0] + arc.radius * t.cos(), arc.center[1] + arc.radius * t.sin(), a.z + (b.z - a.z) * f]
                })
                .collect()
        }
        None => vec![[a.x, a.y, a.z], [b.x, b.y, b.z]],
    };
    styled(out, Some(ProxyStyle::default()), points);
    Some(())
}

/// A fitting or appurtenance without a drawn cache: a leg from its middle to each port.
fn pressure_part(data: &ToolsetEntity, out: &mut Decoded) -> Option<()> {
    let ports = data.pressure_ports().filter(|p| !p.is_empty())?;
    let n = ports.len() as f64;
    let mid = ports.iter().fold([0.0; 3], |m, p| [m[0] + p.position.x / n, m[1] + p.position.y / n, m[2] + p.position.z / n]);
    for p in &ports {
        styled(out, Some(ProxyStyle::default()), vec![mid, [p.position.x, p.position.y, p.position.z]]);
    }
    Some(())
}

/// Plan component of a feature line style that draws the line.
const FEATURE_LINE: usize = 0;

/// The topology of the site of the feature line `data`, and which of its
/// edges the line is.
fn feature_line_edge(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Option<(c3d::Topology, usize)> {
    let container = object_arch(document, data.feature_line_container()?)?;
    // The site's gradings are listed with its members but own no edge.
    let grading = |h: &u64| match document.get_entity(Handle::new(*h)) {
        Some(EntityType::Extended(x)) => matches!(&x.data, ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_GRADING"),
        _ => false,
    };
    let members: Vec<u64> = container.site_members().into_iter().filter(|h| !grading(h)).collect();
    let topology = container.topology()?;
    // A siteless line has a container of its own that lists no members.
    let index = if members.is_empty() && topology.edges.len() == 1 {
        0
    } else {
        if members.len() != topology.edges.len() {
            return None;
        }
        members.iter().position(|h| *h == handle)?
    };
    Some((topology, index))
}

/// The points of the feature line `data`, each with the bulge of the piece
/// it starts; `None` for another object.
pub(super) fn feature_line_points(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Option<Vec<([f64; 3], f64)>> {
    if data.dxf_name != "AECC_FEATURE_LINE" {
        return None;
    }
    let (topology, index) = feature_line_edge(data, handle, document)?;
    Some(topology.edges.get(index)?.iter().map(|v| ([v.point.x, v.point.y, v.z], v.bulge)).collect())
}

/// The record that holds the points of the feature line `data`.
pub(super) fn feature_line_record<'a>(data: &ToolsetEntity, document: &'a document::Document) -> Option<&'a [u8]> {
    if data.dxf_name != "AECC_FEATURE_LINE" {
        return None;
    }
    object_arch(document, data.feature_line_container()?)?.raw_dwg_data.as_deref()
}

/// A feature line keeps no geometry of its own: it is an edge of its site's
/// topology, with the elevations in the nodes.
fn feature_line(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    let (topology, index) = feature_line_edge(data, handle, document)?;
    let points: Vec<[f64; 3]> = topology.edge_points(index).into_iter().map(|p| [p.x, p.y, p.z]).collect();
    // A grading's daylight or projection line draws with the grading's styles.
    // A grading without projection lines has 0 for their edges: an edge with
    // no id must not match them.
    let edge = topology.edge_ids.get(index).copied().filter(|id| *id != 0);
    let site = Handle::new(data.feature_line_container()?);
    let faces: Vec<c3d::SiteGrading> = edge
        .map(|edge| c3d::site_grading_faces(document, site).into_iter().filter(|g| [g.daylight_edge, g.start_edge, g.end_edge].contains(&edge)).collect())
        .unwrap_or_default();
    if let (Some(edge), Some(first)) = (edge, faces.first()) {
        if first.daylight_edge != edge {
            grading_edge(document, &topology, first, None, &[&points], view, out);
        } else {
            daylight_edge(document, &topology, index, &faces, &points, view, out);
        }
        return Some(());
    }
    let components = style_components(document, &data.decode().handles, "AECC_FEATURELINE_STYLE", view);
    styled(out, component(document, components.as_deref(), FEATURE_LINE), points);
    Some(())
}

const SURVEY_FIGURE: &str = "AECC_SVFIGURE";
/// The first component of the styles of survey figures and catchments: the
/// lines of the figure, the boundary of the catchment.
const OUTLINE: usize = 0;

/// Whether `data` is drawn from its record although the drawing holds a
/// picture of it: a surface shown with less detail, and a survey figure, whose
/// picture is the box around it.
pub fn drawn_over_picture(data: &ToolsetEntity) -> bool {
    is_reduced(data) || data.dxf_name == SURVEY_FIGURE
}

/// The lines of a survey figure, round where the container of its own keeps
/// arcs.
// ponytail: without the markers its style can show on its points: which of
// the style's references marks which point is not known, and no style seen
// shows one in plan.
fn survey_figure(data: &ToolsetEntity, handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
    let own = site_topology(document, handle).filter(|topology| topology.edges.len() == 1).map(|topology| topology.edge_points(0));
    let points = own.or_else(|| data.survey_figure_geometry().map(|figure| figure.vertices))?;
    let components = style_components(document, &data.decode().handles, "AECC_SVFIGURE_STYLE", view);
    styled(out, component(document, components.as_deref(), OUTLINE), points.into_iter().map(|p| [p.x, p.y, p.z]).collect());
    Some(())
}

/// The boundary of a catchment, whose style draws in plan alone.
fn catchment(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let boundary = data.catchment_boundary()?;
    let components = style_components(document, &data.decode().handles, "AECC_CATCHMENT_STYLE", ViewDirection::Plan);
    styled(out, component(document, components.as_deref(), OUTLINE), boundary.into_iter().map(|p| [p.x, p.y, p.z]).collect());
    Some(())
}

/// An intersection is the marker of its style where its first road reaches
/// it.
fn intersection(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let station = *data.intersection_layout()?.road_stations.first()?;
    let handles = data.decode().handles;
    let road = crate::entities::corridor::path(alignment_among(document, &handles)?).ok()?;
    let at = road.at(station)?.point;
    let style = handles.iter().filter_map(|h| object_arch(document, *h)).find(|o| o.dxf_name == "AECC_INTERSECTION_STYLE")?;
    let (symbol, drawn) = style.decode().handles.into_iter().find_map(|h| marker_style(document, h))?;
    marker(out, drawn, Vector2::new(at[0], at[1]), &symbol, drawing_scale(document));
    Some(())
}

/// A grading draws its center marker where the record keeps its anchor,
/// with its cut style's Center Marker component, at the style's marker size
/// (measured: the cut style's marker, 2% of the screen across).
fn grading(handle: u64, document: &document::Document, view: ViewDirection, out: &mut Decoded) -> Option<()> {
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
fn daylight_edge(document: &document::Document, topology: &c3d::Topology, index: usize, faces: &[c3d::SiteGrading], points: &[[f64; 3]], view: ViewDirection, out: &mut Decoded) {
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
fn grading_edge(document: &document::Document, topology: &c3d::Topology, g: &c3d::SiteGrading, daylight: Option<(&[c3d::TopologyVertex], &[bool])>, runs: &[&[[f64; 3]]], view: ViewDirection, out: &mut Decoded) {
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

fn unit2(v: Vector2) -> Option<Vector2> {
    let l = v.x.hypot(v.y);
    (l > 1e-12).then(|| Vector2::new(v.x / l, v.y / l))
}

/// The middle of a straight or arc piece `(start, end, bulge)`.
fn piece_middle((a, b, bulge): (Vector2, Vector2, f64)) -> Vector2 {
    let chord = b - a;
    (a + b) * 0.5 + Vector2::new(chord.y, -chord.x) * (bulge / 2.0)
}

/// Point and unit direction at `distance` along a polyline.
fn point_at(run: &[Vector2], distance: f64) -> Option<(Vector2, Vector2)> {
    // A station measured along the curves passes the end of their chords
    // by a little (about 1e-4 of the length); it still names the end.
    let end_tolerance = 1e-3 + 2e-4 * distance.abs();
    let mut left = distance;
    let mut last = None;
    for pair in run.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(&b);
        if length <= 0.0 {
            continue;
        }
        let d = (b - a) * (1.0 / length);
        if left <= length {
            return Some((a + d * left, d));
        }
        left -= length;
        last = Some((b, d));
    }
    last.filter(|_| left <= end_tolerance)
}

fn label_group(data: &ToolsetEntity, handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    use property as p;
    let handles = data.decode().handles;
    let name = data.dxf_name.as_str();
    let alignment = handles
        .iter()
        .find_map(|h| arch_of(document, *h, CivilKind::Alignment));
    let style = label_style(document, &handles);
    match name {
        "AECC_ALIGNMENT_STATION_LABEL_GROUP" | "AECC_ALIGNMENT_MINOR_STATION_LABEL_GROUP" => {
            let alignment = alignment?;
            let major = name == "AECC_ALIGNMENT_STATION_LABEL_GROUP";
            let start = alignment.alignment_start_station().unwrap_or(0.0);
            let runs = alignment.alignment_polylines();
            let run = runs.first()?;
            let scale = drawing_scale(document);
            let _ = major;
            let shown = shown_stations(Some(alignment));
            let reference = handles
                .iter()
                .find(|h| arch_of(document, **h, CivilKind::Profile).is_some())
                .map(|h| profile_runs(document, *h))
                .unwrap_or_default();
            // The group also labels the alignment's start and end.
            let length: f64 = run.windows(2).map(|w| w[0].distance(&w[1])).sum();
            let mut stations = data.label_stations();
            for edge in [start, start + length] {
                if !stations.iter().any(|s| (s - edge).abs() < 1e-6) {
                    stations.push(edge);
                }
            }
            stations.sort_by(f64::total_cmp);
            for station in stations {
                let Some((at, d)) = point_at(run, station - start) else {
                    continue;
                };
                let b = at;
                if let Some(style) = &style {
                    for &(block, size) in &style.ticks {
                        tick(out, document, style.layer, block, at, d.y.atan2(d.x), size * scale);
                    }
                }
                if let Some(style) = &style {
                    let value = |property: u32, options: &[u32]| match property {
                        p::STATION => Some(LabelPart::format_value(options, shown(station))),
                        // A reference text naming a profile: its elevation here.
                        REFERENCE_PROFILE_ELEVATION => {
                            elevation_at(&reference, station).map(|v| LabelPart::format_value(options, v))
                        }
                        REFERENCE_PROFILE_GRADE => grade_at(&reference, station).map(|v| LabelPart::format_value(options, v)),
                        _ => None,
                    };
                    place(out, document, style, b, d.y.atan2(d.x), &value);
                }
            }
        }
        "AECC_ALIGNMENT_GEOMPOINT_LABEL_GROUP" => {
            let alignment = alignment?;
            let style = style?;
            let start = alignment.alignment_start_station().unwrap_or(0.0);
            let runs = alignment.alignment_polylines();
            let run = runs.first()?;
            let scale = drawing_scale(document);
            let masks = alignment.alignment_masked_ranges();
            let shown = shown_stations(Some(alignment));
            let name = alignment.alignment_name().unwrap_or_default();
            // The kinds the group labels: 1 the beginning, 2 the end, 3 and
            // up the points between (which are not told apart here).
            let kinds = data.label_geometry_point_kinds();
            let points = alignment.alignment_geometry_points();
            let last = points.len().saturating_sub(1);
            for (i, point) in points.into_iter().enumerate() {
                let kind = if i == 0 { 1 } else if i == last { 2 } else { 0 };
                let listed = if kind == 0 { kinds.iter().any(|k| *k >= 3) } else { kinds.contains(&kind) };
                if !kinds.is_empty() && !listed {
                    continue;
                }
                if masked(start + point.distance, &masks) {
                    continue;
                }
                let Some((at, d)) = point_at(run, point.distance) else {
                    continue;
                };
                let heading = d.y.atan2(d.x);
                for &(block, size) in &style.ticks {
                    tick(out, document, style.layer, block, at, heading, size * scale);
                }
                // A dragged label hangs at its offset, a leader back to the
                // point; otherwise from the end of the line component, in its
                // direction.
                let dragged = data.label_dragged_offset();
                let (tip, frame) = match style.lines.first() {
                    _ if dragged.is_some() => {
                        let tip = at + dragged.unwrap();
                        styled(out, Some(label_line_style(style.layer)), vec![[at.x, at.y, 0.0], [tip.x, tip.y, 0.0]]);
                        (tip, heading)
                    }
                    Some(&(length, angle)) => {
                        let frame = heading + angle;
                        let tip = at + Vector2::new(frame.cos(), frame.sin()) * (length * scale);
                        styled(out, Some(label_line_style(style.layer)), vec![[at.x, at.y, 0.0], [tip.x, tip.y, 0.0]]);
                        (tip, frame)
                    }
                    None => (at, heading),
                };
                let station = start + point.distance;
                let value = |property: u32, options: &[u32]| match property {
                    p::GEOMETRY_POINT => Some(point.name.to_string()),
                    p::ALIGNMENT_NAME => Some(name.clone()),
                    p::STATION => Some(LabelPart::format_value(options, shown(station))),
                    _ => None,
                };
                place(out, document, &style, tip, frame, &value);
            }
        }
        "AECC_SAMPLELINE_LABELING" => {
            let group = handles
                .iter()
                .find_map(|h| arch_of(document, *h, CivilKind::SampleLineGroup))?;
            let style = style?;
            let template = group.sample_line_name_template().unwrap_or_default();
            let shown = shown_stations(alignment_among(document, &group.decode().handles));
            for (station, left, right) in sample_lines(group, document)? {
                let name: String = template
                    .iter()
                    .map(|part| match part {
                        LabelPart::Text(text) => text.clone(),
                        LabelPart::Field { options, .. } => LabelPart::format_value(options, shown(station)),
                        LabelPart::NewLine => String::new(),
                    })
                    .collect();
                let value = |property: u32, _: &[u32]| (property == p::SAMPLE_LINE_NAME).then(|| name.clone());
                let d = right - left;
                place(out, document, &style, left, d.y.atan2(d.x), &value);
            }
        }
        "AECC_STATION_ELEVATION_LABEL" => {
            let style = style?;
            let at = data.label_anchor()?;
            let (frame, view) = document
                .entities()
                .filter_map(|e| match e {
                    EntityType::Extended(x) => match &x.data {
                        ExtendedEntityData::Civil(view) => view.profile_view_frame().map(|f| (f, view)),
                        _ => None,
                    },
                    _ => None,
                })
                .find(|(f, _)| {
                    let top = f.to_drawing(f.station_max, f.elevation_max);
                    at.x >= f.origin.x && at.y >= f.origin.y && at.x <= top.x && at.y <= top.y
                })?;
            let shown = shown_stations(alignment_among(document, &view.decode().handles));
            let station = shown(frame.station_min + (at.x - frame.origin.x));
            let elevation = frame.elevation_min + (at.y - frame.origin.y) / frame.vertical_scale;
            let value = |property: u32, options: &[u32]| match property {
                p::STATION => Some(LabelPart::format_value(options, station)),
                ELEVATION => Some(LabelPart::format_value(options, elevation)),
                _ => None,
            };
            place(out, document, &style, at, 0.0, &value);
        }
        "AECC_PARCEL_SEGMENT_LABEL" => {
            // The label of a lot line's piece (between two of its nodes):
            // the piece whose middle is nearest the label's anchor.
            let label = data.segment_label()?;
            let at = data.parcel_segment_label_place()?.anchor;
            let run = lot_line_vertices(label.labeled, document)?;
            let (a, b, bulge) = run
                .windows(2)
                .map(|w| (w[0].point, w[1].point, w[0].bulge))
                .min_by(|x, y| piece_middle(*x).distance(&at).total_cmp(&piece_middle(*y).distance(&at)))?;
            let chord = b - a;
            let length = chord.length();
            // ponytail: an arc piece's direction at its middle is its
            // chord's; a label anchored elsewhere on an arc reads it too.
            let direction = chord.y.atan2(chord.x);
            let sweep = 4.0 * bulge.atan();
            let (style, radius, arc) = if bulge.abs() > 1e-12 {
                let radius = length / (2.0 * (sweep / 2.0).sin().abs());
                (label.label_style, radius, radius * sweep.abs())
            } else {
                (label.alt_label_style, 0.0, length)
            };
            let style = collector(document, object_arch(document, style)?);
            // A length field's unit option: 2097 feet, 2098 metres
            // (measured: the curve style's "L=724.06" on a 220.69 m arc).
            let drawing_mm = crate::entities::units::insunits_to_mm(document.header.insertion_units).unwrap_or(1000.0);
            let unit = |options: &[u32], v: f64| match () {
                _ if options.contains(&2097) => v * drawing_mm / 304.8,
                _ if options.contains(&2098) => v * drawing_mm / 1000.0,
                _ => v,
            };
            let value = |property: u32, options: &[u32]| match property {
                SEGMENT_BEARING => Some(bearing(direction, options)),
                SEGMENT_LENGTH => Some(LabelPart::format_value(options, unit(options, arc))),
                SEGMENT_RADIUS if radius > 0.0 => Some(LabelPart::format_value(options, unit(options, radius))),
                // Measured: decimal degrees ("Δ=87.21").
                SEGMENT_DELTA if radius > 0.0 => Some(LabelPart::format_value(options, sweep.abs().to_degrees())),
                _ => None,
            };
            place(out, document, &style, at, direction, &value);
        }
        "AECC_PROFILE_PROJECTION_LABEL" => {
            // An object projected into a profile view, labelled at its
            // place in the view.
            let style = style?;
            let at = data.label_anchor()?;
            let view = handles.iter().find_map(|h| arch_of(document, *h, CivilKind::ProfileView))?;
            let frame = view.profile_view_frame()?;
            let shown = shown_stations(alignment_among(document, &view.decode().handles));
            let station = shown(frame.station_min + (at.x - frame.origin.x));
            let elevation = frame.elevation_min + (at.y - frame.origin.y) / frame.vertical_scale;
            let value = |property: u32, options: &[u32]| match property {
                p::PROJECTION_STATION => Some(LabelPart::format_value(options, station)),
                p::PROJECTION_ELEVATION => Some(LabelPart::format_value(options, elevation)),
                _ => None,
            };
            place(out, document, &style, at, 0.0, &value);
        }
        "AECC_PROFILEDATABAND_LABELGROUP" => {
            let view = handles
                .iter()
                .find_map(|h| arch_of(document, *h, CivilKind::ProfileView))?;
            let frame = view.profile_view_frame()?;
            let view_handles = view.decode().handles;
            let slot = band_slot(document, view, handle)?;
            let band = slot.style;
            let eg = slot.profiles.first().map(|p| profile_runs(document, p.0)).unwrap_or_default();
            let fg = slot.profiles.get(1).map(|p| profile_runs(document, p.0)).unwrap_or_default();
            let collectors: Vec<LabelStyle> = band
                .decode()
                .handles
                .iter()
                .filter_map(|h| object_arch(document, *h))
                .filter(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE")
                .map(|o| collector(document, o))
                .collect();
            let has_field = |s: &&LabelStyle, wanted: Option<u32>| {
                s.components.iter().any(|c| {
                    c.content.iter().any(|part| matches!(part, LabelPart::Field { property, .. } if wanted.is_none_or(|w| *property == w)))
                })
            };
            // The station label when the band has one, else its first
            // labelled field.
            let style = collectors
                .iter()
                .find(|s| has_field(s, Some(p::STATION)))
                .or_else(|| collectors.iter().find(|s| has_field(s, None)))?;
            let (top, height) = (slot.top, slot.height);
            let band_components = band.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h));
            let ticks = component(document, Some(&band_components), BAND_MAJOR_TICKS);
            let shown = shown_stations(alignment_among(document, &view_handles));
            for station in data.label_stations() {
                let x = frame.to_drawing(station, frame.elevation_min).x;
                styled(out, ticks, vec![[x, top, 0.0], [x, top - height, 0.0]]);
                let value = |property: u32, options: &[u32]| match property {
                    p::STATION => Some(LabelPart::format_value(options, shown(station))),
                    EG_ELEVATION => elevation_at(&eg, station).map(|v| LabelPart::format_value(options, v)),
                    FG_ELEVATION => elevation_at(&fg, station).map(|v| LabelPart::format_value(options, v)),
                    _ => None,
                };
                band_texts(out, document, style, x, top, height, &value);
            }
        }
        "AECC_HORIZONTALGEOMETRYBAND_LABELGROUP" => {
            let view = handles.iter().find_map(|h| arch_of(document, *h, CivilKind::ProfileView))?;
            let frame = view.profile_view_frame()?;
            let view_handles = view.decode().handles;
            let slot = band_slot(document, view, handle)?;
            let alignment = alignment_among(document, &view_handles)?;
            let collectors = band_collectors(document, slot.style);
            let shown = shown_stations(Some(alignment));
            let mut station = alignment.alignment_start_station().unwrap_or(0.0);
            for (piece, curvature, points) in alignment.alignment_pieces_with_curvature() {
                // Band label kinds: curve, curve, spiral, title, tangent.
                // A curve's radius is the one its element was solved with.
                let radius = (curvature.abs() > 1e-12).then(|| 1.0 / curvature.abs());
                let index = match piece {
                    AlignmentPiece::Curve => 0,
                    AlignmentPiece::Spiral => 2,
                    AlignmentPiece::Line => 4,
                };
                // A curve's chords measured along its arc.
                let length: f64 = points
                    .windows(2)
                    .map(|w| {
                        let chord = w[0].distance(&w[1]);
                        radius.map_or(chord, |r| 2.0 * r * (chord / (2.0 * r)).min(1.0).asin())
                    })
                    .sum();
                let start = station;
                station += length;
                let Some(style) = collectors.get(index) else { continue };
                let value = |property: u32, options: &[u32]| match property {
                    PIECE_LENGTH => Some(LabelPart::format_value(options, length)),
                    PIECE_RADIUS => radius.map(|r| LabelPart::format_value(options, r)),
                    PIECE_START_STATION => Some(LabelPart::format_value(options, shown(start))),
                    _ => None,
                };
                let at = |s: f64| frame.to_drawing(s, frame.elevation_min).x;
                for component in &style.components {
                    // Anchored components sit at the piece's start, the rest
                    // at its middle.
                    let x = if component.anchor_point.is_some() { at(start) } else { at(start + length / 2.0) };
                    let single = LabelStyle { layer: style.layer, components: vec![component.clone()], colors: Vec::new(), ticks: Vec::new(), lines: Vec::new(), shown_lines: 0, font: style.font.clone() };
                    place(out, document, &single, Vector2::new(x, slot.top - slot.height / 2.0), 0.0, &value);
                }
            }
        }
        "AECC_VERTICALGEOMETRYBAND_LABELGROUP" => {
            let view = handles.iter().find_map(|h| arch_of(document, *h, CivilKind::ProfileView))?;
            let frame = view.profile_view_frame()?;
            let slot = band_slot(document, view, handle)?;
            let collectors = band_collectors(document, slot.style);
            let pvis = slot.profiles.iter().map(|p| p.1.profile_pvis()).find(|v| v.len() >= 2)?;
            let at = |s: f64| frame.to_drawing(s, frame.elevation_min).x;
            let middle = slot.top - slot.height / 2.0;
            // Band label kinds: title, rising tangent, crest, sag, falling
            // tangent.
            for pair in pvis.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let run = b.point.x - a.point.x;
                if run <= 0.0 {
                    continue;
                }
                let grade = (b.point.y - a.point.y) / run;
                let length = run - a.curve_length / 2.0 - b.curve_length / 2.0;
                let Some(style) = collectors.get(if grade >= 0.0 { 1 } else { 4 }) else { continue };
                let value = |property: u32, options: &[u32]| match property {
                    TANGENT_LENGTH => Some(LabelPart::format_value(options, length)),
                    p::TANGENT_GRADE => Some(LabelPart::format_value(options, grade)),
                    _ => None,
                };
                let x = at(a.point.x + a.curve_length / 2.0 + length / 2.0);
                place(out, document, style, Vector2::new(x, middle), 0.0, &value);
            }
            for (i, pvi) in pvis.iter().enumerate().filter(|(_, v)| v.curve_length > 0.0) {
                let (Some(before), Some(after)) = (i.checked_sub(1).and_then(|j| pvis.get(j)), pvis.get(i + 1)) else { continue };
                let g1 = (pvi.point.y - before.point.y) / (pvi.point.x - before.point.x);
                let g2 = (after.point.y - pvi.point.y) / (after.point.x - pvi.point.x);
                let Some(style) = collectors.get(if g2 < g1 { 2 } else { 3 }) else { continue };
                let value = |property: u32, options: &[u32]| {
                    (property == p::CURVE_LENGTH).then(|| LabelPart::format_value(options, pvi.curve_length))
                };
                place(out, document, style, Vector2::new(at(pvi.point.x), middle), 0.0, &value);
            }
        }
        "AECC_VALIGNMENT_LINE_LABEL_GROUP"
        | "AECC_VALIGNMENT_PVI_LABEL_GROUP"
        | "AECC_VALIGNMENT_SAGCURVE_LABEL_GROUP"
        | "AECC_VALIGNMENT_CRESTCURVE_LABEL_GROUP" => {
            let style = style?;
            let profile = handles
                .iter()
                .find_map(|h| arch_of(document, *h, CivilKind::Profile))?;
            let view = handles
                .iter()
                .find_map(|h| arch_of(document, *h, CivilKind::ProfileView))?;
            let frame = view.profile_view_frame()?;
            let pvis = profile.profile_pvis();
            // The group labels the elevations the profile holds: beside a
            // ground line that has moved off them they would be wrong.
            if handles.iter().find(|h| arch_of(document, **h, CivilKind::Profile).is_some()).is_some_and(|h| !holds_its_ground(document, *h)) {
                return None;
            }
            let shown = shown_stations(alignment_among(document, &profile.decode().handles));
            // The group names the entities it labels: a tangent by its id,
            // a curve by its id. A PVI label's record names the tangents
            // on both sides of its PVI, or the first or last tangent for
            // the profile's start or end.
            let ids = data.label_entity_ids();
            let chain = profile.profile_entity_ids();
            let tangents: Vec<(i32, Option<f64>)> = chain.iter().filter(|e| !e.1).map(|e| (e.0, e.2)).collect();
            let mut curve_pvi = std::collections::HashMap::new();
            let mut seen = 0;
            for &(id, curve, _) in &chain {
                if curve {
                    curve_pvi.insert(id, seen);
                } else {
                    seen += 1;
                }
            }
            let pvi_records: Vec<Vec<i32>> = {
                let tangent_ids: Vec<i32> = tangents.iter().map(|t| t.0).collect();
                // A record's ids are followed within 140 bits by its
                // `0x00FC320C`; other values read the same way are not ids.
                const PVI_RECORD_END: i32 = 0x00FC_320C;
                let refs = data.label_entity_refs();
                let ends: Vec<usize> = refs.iter().filter(|r| r.1 == PVI_RECORD_END).map(|r| r.0).collect();
                let mut records: Vec<Vec<i32>> = Vec::new();
                let mut last_at = None;
                for &(at, id) in &refs {
                    if !tangent_ids.contains(&id) || !ends.iter().any(|e| *e > at && *e - at <= 140) {
                        continue;
                    }
                    match (records.last_mut(), last_at) {
                        (Some(record), Some(prev)) if at - prev < 120 => record.push(id),
                        _ => records.push(vec![id]),
                    }
                    last_at = Some(at);
                }
                records
            };
            // Stations of the PVIs those records name.
            let pvi_stations: Vec<f64> = pvi_records
                .iter()
                .enumerate()
                .filter_map(|(i, record)| {
                    let position = |id: i32| tangents.iter().position(|t| t.0 == id);
                    let mut at: Vec<usize> = record.iter().filter_map(|id| position(*id)).collect();
                    at.sort_unstable();
                    match at.as_slice() {
                        [0] if i == 0 => pvis.first().map(|p| p.point.x),
                        [k] if *k + 1 == tangents.len() => pvis.last().map(|p| p.point.x),
                        [k, ..] => tangents[*k].1.or_else(|| pvis.get(k + 1).map(|p| p.point.x)),
                        [] => None,
                    }
                })
                .collect();
            let labelled = |index: usize| -> bool {
                match name {
                    "AECC_VALIGNMENT_LINE_LABEL_GROUP" => tangents.get(index).is_some_and(|t| ids.contains(&t.0)),
                    // Groups written without records label every PVI.
                    "AECC_VALIGNMENT_PVI_LABEL_GROUP" => {
                        pvi_records.is_empty() || pvis.get(index).is_some_and(|p| pvi_stations.iter().any(|s| (s - p.point.x).abs() < 1e-6))
                    }
                    _ => ids.iter().any(|id| curve_pvi.get(id) == Some(&index)),
                }
            };
            let inside = |q: Vector2| q.x >= frame.station_min - 1e-6 && q.x <= frame.station_max + 1e-6;
            let at = |q: Vector2| frame.to_drawing(q.x, q.y);
            let scale = drawing_scale(document);
            for (index, pvi) in pvis.iter().enumerate() {
                if !labelled(index) {
                    continue;
                }
                let grade = |a: &document::classes::aec::civil::Pvi, b: &document::classes::aec::civil::Pvi| {
                    (b.point.y - a.point.y) / (b.point.x - a.point.x)
                };
                let grade_in = index.checked_sub(1).map(|i| grade(&pvis[i], pvi));
                let grade_out = pvis.get(index + 1).map(|n| grade(pvi, n));
                match name {
                    "AECC_VALIGNMENT_LINE_LABEL_GROUP" => {
                        let (Some(next), Some(g)) = (pvis.get(index + 1), grade_out) else {
                            continue;
                        };
                        // Half way along the straight part of the tangent:
                        // from the end of this PVI's curve to the start of
                        // the next one's.
                        let mid = if g.is_finite() {
                            let from = pvi.point.x + pvi.curve_length / 2.0;
                            let to = next.point.x - next.curve_length / 2.0;
                            let station = (from + to) / 2.0;
                            Vector2::new(station, pvi.point.y + g * (station - pvi.point.x))
                        } else {
                            (pvi.point + next.point) * 0.5
                        };
                        if !inside(mid) {
                            continue;
                        }
                        let (a, b) = (at(pvi.point), at(next.point));
                        let value = |property: u32, options: &[u32]| {
                            (property == p::TANGENT_GRADE).then(|| {
                                if g.is_finite() {
                                    LabelPart::format_value(options, g)
                                } else {
                                    "Vertical".to_string()
                                }
                            })
                        };
                        place(out, document, &style, at(mid), (b.y - a.y).atan2(b.x - a.x), &value);
                    }
                    "AECC_VALIGNMENT_PVI_LABEL_GROUP" => {
                        // A start or end past the view is labelled where the
                        // profile crosses the view's edge.
                        let edge = |point: Vector2, other: Option<&document::classes::aec::civil::Pvi>| {
                            let station = point.x.clamp(frame.station_min, frame.station_max);
                            match other {
                                Some(o) if station != point.x && o.point.x != point.x => {
                                    Vector2::new(station, point.y + (o.point.y - point.y) * (station - point.x) / (o.point.x - point.x))
                                }
                                _ => point,
                            }
                        };
                        let point = if index == 0 {
                            edge(pvi.point, pvis.get(1))
                        } else if index + 1 == pvis.len() {
                            edge(pvi.point, index.checked_sub(1).and_then(|i| pvis.get(i)))
                        } else {
                            pvi.point
                        };
                        if !inside(point) {
                            continue;
                        }
                        let pvi = &document::classes::aec::civil::Pvi { point, curve_length: pvi.curve_length };
                        let q = at(pvi.point);
                        let Some(&(length, angle)) = style.lines.first() else {
                            continue;
                        };
                        let top = q + Vector2::new(angle.cos(), angle.sin()) * (length * scale);
                        styled(out, Some(label_line_style(style.layer)), vec![[q.x, q.y, 0.0], [top.x, top.y, 0.0]]);
                        let value = |property: u32, options: &[u32]| match property {
                            p::PVI_STATION => Some(LabelPart::format_value(options, shown(pvi.point.x))),
                            p::PVI_ELEVATION => Some(LabelPart::format_value(options, pvi.point.y)),
                            _ => None,
                        };
                        place(out, document, &style, top, angle, &value);
                    }
                    _ => {
                        let (Some(g0), Some(g1)) = (grade_in, grade_out) else {
                            continue;
                        };
                        let sag = g1 > g0;
                        let wanted = (name == "AECC_VALIGNMENT_SAGCURVE_LABEL_GROUP") == sag;
                        let length = pvi.curve_length;
                        if length <= 0.0 || !wanted || !inside(pvi.point) {
                            continue;
                        }
                        let bvc = Vector2::new(pvi.point.x - length / 2.0, pvi.point.y - g0 * length / 2.0);
                        let evc = Vector2::new(pvi.point.x + length / 2.0, pvi.point.y + g1 * length / 2.0);
                        // Extreme point of the parabola, clamped to the curve.
                        let t = (-g0 / (g1 - g0)).clamp(0.0, 1.0) * length;
                        let extreme = Vector2::new(bvc.x + t, bvc.y + g0 * t + (g1 - g0) * t * t / (2.0 * length));
                        let k = length / ((g1 - g0).abs() * 100.0);
                        let value = |property: u32, options: &[u32]| {
                            let v = match property {
                                p::PVI_STATION => shown(pvi.point.x),
                                p::PVI_ELEVATION => pvi.point.y,
                                p::BVC_STATION => shown(bvc.x),
                                p::BVC_ELEVATION => bvc.y,
                                p::EVC_STATION => shown(evc.x),
                                p::EVC_ELEVATION => evc.y,
                                p::HIGH_POINT_STATION | p::LOW_POINT_STATION => shown(extreme.x),
                                p::HIGH_POINT_ELEVATION | p::LOW_POINT_ELEVATION => extreme.y,
                                p::K_VALUE => k,
                                p::CURVE_LENGTH => length,
                                _ => return None,
                            };
                            Some(LabelPart::format_value(options, v))
                        };
                        let (a, b) = (at(bvc), at(evc));
                        let dy = if sag { -0.03 } else { 0.03 } * scale;
                        // The start and end lines mark the curve's ends when
                        // the style shows them.
                        if style.shown_lines > 0 {
                            for q in [a, b] {
                                line(out, vec![[q.x, q.y, 0.0], [q.x, q.y + dy, 0.0]]);
                            }
                        }
                        // A component naming the curve's start or end hangs
                        // from that end's mark; the rest from the PVI.
                        let names = |c: &LabelText, wanted: &[u32]| {
                            c.content.iter().any(|part| matches!(part, LabelPart::Field { property, .. } if wanted.contains(property)))
                        };
                        for component in &style.components {
                            let from = if names(component, &[p::BVC_STATION, p::BVC_ELEVATION]) {
                                a
                            } else if names(component, &[p::EVC_STATION, p::EVC_ELEVATION]) {
                                b
                            } else {
                                at(pvi.point)
                            };
                            let single = LabelStyle {
                                layer: style.layer,
                                components: vec![component.clone()],
                                colors: Vec::new(),
                                ticks: Vec::new(),
                                lines: Vec::new(),
                                shown_lines: 0,
                                font: style.font.clone(),
                            };
                            place(out, document, &single, from + Vector2::new(0.0, dy), std::f64::consts::FRAC_PI_2, &value);
                        }
                    }
                }
            }
        }
        _ => return None,
    }
    Some(())
}

/// Station/elevation label properties Civil 3D writes for profile views.
const ELEVATION: u32 = 33_652_743;
/// Elevations of a data band's first and second profile.
const EG_ELEVATION: u32 = 33_661_044;
const FG_ELEVATION: u32 = 33_661_045;

/// Each sample line as a perpendicular across the parent alignment.
fn sample_lines(
    data: &ToolsetEntity,
    document: &document::Document,
) -> Option<Vec<(f64, Vector2, Vector2)>> {
    let alignment = data
        .decode()
        .handles
        .iter()
        .find_map(|h| arch_of(document, *h, CivilKind::Alignment))?;
    let lines = data.sample_lines()?;
    let start = alignment.alignment_start_station().unwrap_or(0.0);
    let runs = alignment.alignment_polylines();
    let run = runs.first()?;
    Some(
        lines
            .stations
            .iter()
            .filter_map(|station| {
                let (p, d) = point_at(run, station - start)?;
                let n = Vector2::new(-d.y, d.x);
                Some((*station, p + n * lines.left, p - n * lines.right))
            })
            .collect(),
    )
}

fn sample_line_points(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<[f64; 3]>> {
    Some(chains(
        sample_lines(data, document)?
            .into_iter()
            .map(|(_, a, b)| vec![[a.x, a.y, 0.0], [b.x, b.y, 0.0]]),
    ))
}

/// A band's place under its profile view.
struct BandSlot<'a> {
    style: &'a ToolsetObject,
    /// The band's first and second profile, with their handles.
    profiles: Vec<(u64, &'a ToolsetEntity)>,
    top: f64,
    height: f64,
}

fn is_band_style(name: &str) -> bool {
    name.starts_with("AECC_PROFILE_VIEW_") && name.ends_with("_BAND_STYLE")
}

/// The band a band label group labels. A view written from Civil 3D 2018
/// on lists its band label groups first in its references, in band order;
/// an older view lists none, and its only band is the group's. Each band
/// is then `style, null, alignment, profile 1, profile 2` among the view's
/// references. Bands hang below the view, each below the one before.
// ponytail: no gap between bands (none in the drawings seen); read the
// view's per-band gap once a drawing sets one.
fn band_slot<'a>(document: &'a document::Document, view: &'a ToolsetEntity, group: u64) -> Option<BandSlot<'a>> {
    let handles = view.decode().handles;
    let bands: Vec<usize> = (0..handles.len())
        .filter(|&i| object_arch(document, handles[i]).is_some_and(|o| is_band_style(&o.dxf_name)))
        .collect();
    let index = match handles.iter().position(|h| *h == group) {
        Some(i) => i,
        None if bands.len() == 1 => 0,
        None => return None,
    };
    let scale = drawing_scale(document);
    let frame = view.profile_view_frame()?;
    let mut top = frame.origin.y;
    for (k, &at) in bands.iter().enumerate() {
        let style = object_arch(document, handles[at])?;
        let height = style.band_height().unwrap_or(0.0) * scale;
        if k == index {
            let profiles = handles
                .get(at + 3..at + 5)?
                .iter()
                .filter_map(|h| Some((*h, arch_of(document, *h, CivilKind::Profile)?)))
                .collect();
            return Some(BandSlot { style, profiles, top, height });
        }
        top -= height;
    }
    None
}

/// Label styles of a band style, one per band label kind.
fn band_collectors(document: &document::Document, band: &ToolsetObject) -> Vec<LabelStyle> {
    band.decode()
        .handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .filter(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE")
        .map(|o| collector(document, o))
        .collect()
}

/// A data band's texts at `x`, each hanging from the band's top, middle or
/// bottom.
fn band_texts(
    out: &mut Decoded,
    document: &document::Document,
    style: &LabelStyle,
    x: f64,
    top: f64,
    height: f64,
    value: &dyn Fn(u32, &[u32]) -> Option<String>,
) {
    for text in &style.components {
        // An anchor the style does not store reads as the band's middle.
        let y = match text.anchor_point {
            Some(1) | None => top - height / 2.0,
            Some(2) => top - height,
            _ => top,
        };
        let single = LabelStyle {
            layer: style.layer,
            components: vec![text.clone()],
            colors: Vec::new(),
            ticks: Vec::new(),
            lines: Vec::new(),
            shown_lines: 0,
            font: style.font.clone(),
        };
        place(out, document, &single, Vector2::new(x, y), 0.0, value);
    }
}

/// Horizontal geometry band fields: a piece's length, radius and start
/// station.
const PIECE_LENGTH: u32 = 33_607_936;
const PIECE_RADIUS: u32 = 33_608_069;
const PIECE_START_STATION: u32 = 33_607_937;
/// Reference text field: the referenced profile's elevation at the label.
const REFERENCE_PROFILE_ELEVATION: u32 = 33_618_432;
/// Reference text field: the referenced profile's grade at the label.
const REFERENCE_PROFILE_GRADE: u32 = 33_618_433;
/// Vertical geometry band field: a tangent's horizontal length.
const TANGENT_LENGTH: u32 = 33_616_386;

/// Grade at a station on station/elevation runs: the segment's ahead of
/// it.
fn grade_at(runs: &[Vec<Vector2>], station: f64) -> Option<f64> {
    runs.iter().find_map(|run| {
        run.windows(2).find_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (a.x <= station && station < b.x).then(|| (b.y - a.y) / (b.x - a.x))
        })
    })
}

/// Elevation of a station on station/elevation runs.
fn elevation_at(runs: &[Vec<Vector2>], station: f64) -> Option<f64> {
    // A station a rounding past a run's end still reads its end.
    const SLACK: f64 = 1e-7;
    runs.iter().find_map(|run| {
        run.windows(2).find_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (a.x - SLACK <= station && station <= b.x + SLACK && b.x > a.x)
                .then(|| a.y + (b.y - a.y) * (station.clamp(a.x, b.x) - a.x) / (b.x - a.x))
        })
    })
}

/// Profile view style components (`ProfileViewDisplayStyleType`, in
/// record order): per axis the line, its major and minor annotation and
/// ticks; then the grid.
const VIEW_TITLE: usize = 0;
const VIEW_LEFT: usize = 1;
const VIEW_RIGHT: usize = 7;
const VIEW_TOP: usize = 13;
const VIEW_BOTTOM: usize = 19;
const VIEW_GRID_HORIZONTAL_MAJOR: usize = 25;
const VIEW_GRID_HORIZONTAL_MINOR: usize = 26;
const VIEW_GRID_VERTICAL_MAJOR: usize = 27;
const VIEW_GRID_VERTICAL_MINOR: usize = 28;
const VIEW_GRID_GEOMETRY_POINTS: usize = 29;
/// A mass haul view has an axis more, at volume 0, ahead of its grid.
const VIEW_MIDDLE: usize = 25;
const AXIS_COMPONENTS: usize = 6;
/// Offsets from an axis's line component to its other components.
const AXIS_TITLE: usize = 1;
const AXIS_MAJOR_ANNOTATION: usize = 2;
const AXIS_MINOR_ANNOTATION: usize = 3;
const AXIS_MAJOR_TICKS: usize = 4;
const AXIS_MINOR_TICKS: usize = 5;

/// Profile style components in profile views: a leading record, then
/// `ProfileDisplayStyleProfileType` in value order.
const PROFILE_LINE: usize = 1;
const PROFILE_CURVE: usize = 2;
const PROFILE_SYMMETRICAL_PARABOLA: usize = 3;
const PROFILE_ASYMMETRICAL_PARABOLA: usize = 4;
const PROFILE_LINE_EXTENSIONS: usize = 6;
/// Data band style: ticks at the band's major stations.
const BAND_MAJOR_TICKS: usize = 3;

/// Multiples of `step` from `from` to `to`, both ends included.
fn multiples(from: f64, to: f64, step: f64) -> Vec<f64> {
    if !(step > 0.0) || to < from {
        return Vec::new();
    }
    let eps = 1e-9 * step.max(1.0);
    let first = (from / step - eps).ceil() as i64;
    let last = (to / step + eps).floor() as i64;
    (first..=last.min(first + 10_000)).map(|i| i as f64 * step).collect()
}

/// The frame, the grid and the axes of the view of a profile or a section:
/// `range` its lowest and highest station or offset and elevation, `at` where
/// one is drawn, `marks` where a vertical line of its own runs, `shown` what
/// its horizontal axes read for a value, and `field` what a field of its
/// titles reads.
fn graph(
    document: &document::Document,
    view_style: Option<&ToolsetObject>,
    (s0, s1, e0, e1): (f64, f64, f64, f64),
    at: &dyn Fn(f64, f64) -> [f64; 3],
    marks: &[f64],
    shown: &dyn Fn(f64) -> f64,
    field: &dyn Fn(u32, &[u32]) -> Option<String>,
    out: &mut Decoded,
) {
    let components = view_style.map(|s| s.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h)));
    let style = |index| component(document, components.as_deref(), index);
    let scale = drawing_scale(document);
    let mass_haul = view_style.filter(|s| s.dxf_name == "AECC_MASS_HAUL_VIEW_STYLE");
    let grid = if mass_haul.is_some() { AXIS_COMPONENTS } else { 0 };
    let middle = mass_haul.filter(|_| (e0..=e1).contains(&0.0));
    if middle.is_some() {
        styled(out, style(VIEW_MIDDLE), vec![at(s0, 0.0), at(s1, 0.0)]);
    }
    let middle = middle.and_then(|s| s.mass_haul_middle_axis());
    styled(out, style(VIEW_LEFT), vec![at(s0, e0), at(s0, e1)]);
    styled(out, style(VIEW_RIGHT), vec![at(s1, e0), at(s1, e1)]);
    styled(out, style(VIEW_TOP), vec![at(s0, e1), at(s1, e1)]);
    styled(out, style(VIEW_BOTTOM), vec![at(s0, e0), at(s1, e0)]);
    for &along in marks {
        if (s0..=s1).contains(&along) {
            styled(out, style(grid + VIEW_GRID_GEOMETRY_POINTS), vec![at(along, e0), at(along, e1)]);
        }
    }
    // What a label of the style reads, the value of an axis in its own field.
    let written = |label: &str, axis: Option<f64>| -> Option<Vec<String>> {
        let content = parse_format(label);
        written_lines(&content, &|property, options| match axis {
            Some(value) => Some(LabelPart::format_value(options, value)),
            None => field(property, options),
        })
    };
    let texts = view_style.and_then(|s| s.view_texts());
    // A title stands on its place, moved by its offset; `column` 0 starts
    // there, 1 ends there.
    let mut title = |index: usize, label: &str, [x, y, _]: [f64; 3], offset: [f64; 2], (height, rotation, column): (f64, f64, f64)| {
        let Some((style, lines)) = style(index).zip(written(label, None)) else { return };
        let mut lines: Vec<String> = lines.into_iter().map(|line| line.trim_end().to_string()).collect();
        // Blank lines at its end do not lift it.
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        let foot = Vector2::new(x + offset[0] * scale, y + offset[1] * scale);
        let up = Vector2::new(-rotation.sin(), rotation.cos());
        for (above, text) in lines.into_iter().rev().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
            let p = foot + up * (height * scale * LINE_SPACING * above as f64);
            out.texts.push(ProxyText {
                position: [p.x, p.y, 0.0],
                height: height * scale,
                rotation,
                width_factor: 1.0,
                oblique: 0.0,
                text: text.trim().to_string(),
                font: label_font(document),
                typeface: None,
                style,
                align: [column, 0.0],
            });
        }
    };
    if let Some((name, axes)) = &texts {
        let part = |low: f64, high: f64, place: i32| low + (high - low) * f64::from(place.clamp(0, 2)) / 2.0;
        // Top, bottom, left, right; along the first two it starts at the
        // left, along the others at the top.
        let (along, up, column) = match name.location {
            0 | 1 => (part(s0, s1, name.justification), if name.location == 0 { e1 } else { e0 }, f64::from(name.justification.clamp(0, 2)) / 2.0),
            side => (if side == 2 { s0 } else { s1 }, part(e1, e0, name.justification), if side == 2 { 1.0 } else { 0.0 }),
        };
        title(VIEW_TITLE, &name.text, at(along, up), name.offset, (name.text_height, 0.0, column));
        // ponytail: measured with titles at the middle of their axis; one at
        // an end is centred on that end as well.
        for (axis, line, station) in [(&axes[0], VIEW_LEFT, Some(s0)), (&axes[1], VIEW_RIGHT, Some(s1)), (&axes[2], VIEW_TOP, None), (&axes[3], VIEW_BOTTOM, None)] {
            let name = &axis.title;
            let place = match station {
                Some(station) => at(station, part(e0, e1, name.location)),
                None => at(part(s1, s0, name.location), if line == VIEW_TOP { e1 } else { e0 }),
            };
            title(line + AXIS_TITLE, &name.text, place, name.offset, (name.text_height, name.rotation, 0.5));
        }
        if let Some(name) = middle.as_ref().map(|axis| &axis.title) {
            let place = at(part(s1, s0, name.location), 0.0);
            title(VIEW_MIDDLE + AXIS_TITLE, &name.text, place, name.offset, (name.text_height, name.rotation, 0.5));
        }
    }
    if let Some(axes) = view_style.and_then(|s| s.profile_view_axes()) {
        for elevation in multiples(e0, e1, axes.left.major_interval) {
            styled(out, style(grid + VIEW_GRID_HORIZONTAL_MAJOR), vec![at(s0, elevation), at(s1, elevation)]);
        }
        for elevation in multiples(e0, e1, axes.left.minor_interval) {
            styled(out, style(grid + VIEW_GRID_HORIZONTAL_MINOR), vec![at(s0, elevation), at(s1, elevation)]);
        }
        for station in multiples(s0, s1, axes.bottom.major_interval) {
            styled(out, style(grid + VIEW_GRID_VERTICAL_MAJOR), vec![at(station, e0), at(station, e1)]);
        }
        for station in multiples(s0, s1, axes.bottom.minor_interval) {
            styled(out, style(grid + VIEW_GRID_VERTICAL_MINOR), vec![at(station, e0), at(station, e1)]);
        }
        let labels = |side: usize| texts.as_ref().map(|(_, axes)| [&axes[side].minor.label, &axes[side].major.label]);
        // (labels, axis, line component, ticks run along stations, fixed
        // value, outward direction, text alignment)
        let sides = [
            (labels(0), axes.left, VIEW_LEFT, false, s0, Vector2::new(-1.0, 0.0), [1.0, 0.5]),
            (labels(1), axes.right, VIEW_RIGHT, false, s1, Vector2::new(1.0, 0.0), [0.0, 0.5]),
            (labels(2), axes.top, VIEW_TOP, true, e1, Vector2::new(0.0, 1.0), [0.5, 0.0]),
            (labels(3), axes.bottom, VIEW_BOTTOM, true, e0, Vector2::new(0.0, -1.0), [0.5, 1.0]),
        ];
        let middle = middle.as_ref().map(|m| {
            let axis = ViewAxis {
                major_interval: m.major.interval,
                minor_interval: m.minor.interval,
                major_tick_size: m.major.size,
                minor_tick_size: m.minor.size,
                major_text_height: m.major.text_height,
                minor_text_height: m.minor.text_height,
            };
            (Some([&m.minor.label, &m.major.label]), axis, VIEW_MIDDLE, true, 0.0, Vector2::new(0.0, -1.0), [0.5, 1.0])
        });
        for (labels, axis, line, along_stations, fixed, outward, align) in sides.into_iter().chain(middle) {
            let (from, to) = if along_stations { (s0, s1) } else { (e0, e1) };
            let point = |v: f64| {
                let [x, y, _] = if along_stations { at(v, fixed) } else { at(fixed, v) };
                Vector2::new(x, y)
            };
            for (which, (interval, size, height, ticks, annotation)) in [
                (axis.minor_interval, axis.minor_tick_size, axis.minor_text_height, AXIS_MINOR_TICKS, AXIS_MINOR_ANNOTATION),
                (axis.major_interval, axis.major_tick_size, axis.major_text_height, AXIS_MAJOR_TICKS, AXIS_MAJOR_ANNOTATION),
            ]
            .into_iter()
            .enumerate()
            {
                let half = size * scale / 2.0;
                let mut values: Vec<(f64, bool)> = multiples(from, to, interval).into_iter().map(|v| (v, true)).collect();
                // A station axis also labels the view's first and last
                // station, without a tick of its own.
                if along_stations && annotation == AXIS_MAJOR_ANNOTATION {
                    for end in [from, to] {
                        if !values.iter().any(|(v, _)| (v - end).abs() < 1e-6) {
                            values.push((end, false));
                        }
                    }
                }
                for (value, tick) in values {
                    let p = point(value);
                    let (a, b) = (p - outward * half, p + outward * half);
                    if tick {
                        styled(out, style(line + ticks), vec![[a.x, a.y, 0.0], [b.x, b.y, 0.0]]);
                    }
                    if let Some(text_style) = style(line + annotation) {
                        out.texts.push(ProxyText {
                            position: [b.x, b.y, 0.0],
                            height: height * scale,
                            rotation: 0.0,
                            width_factor: 1.0,
                            oblique: 0.0,
                            text: labels
                                .and_then(|labels| written(labels[which], Some(if along_stations { shown(value) } else { value })))
                                .map(|lines| lines.join(" "))
                                .unwrap_or_default(),
                            font: label_font(document),
                            typeface: None,
                            style: text_style,
                            align,
                        });
                    }
                }
            }
        }
    }
}

/// Axes, ticks, annotation, grid and profiles of a profile view, each
/// styled by its component; profiles by the style the view gives them.
fn profile_view(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let frame = data.profile_view_frame()?;
    let handles = data.decode().handles;
    let view_style = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_PROFILE_VIEW_STYLE");
    let alignment = handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment));
    // A vertical line at every geometry point of the view's alignment.
    let marks: Vec<f64> = alignment
        .into_iter()
        .flat_map(|alignment| {
            let start = alignment.alignment_start_station().unwrap_or(0.0);
            alignment.alignment_geometry_points().into_iter().map(move |point| start + point.distance)
        })
        .collect();
    let at = |station: f64, elevation: f64| {
        let p = frame.to_drawing(station, elevation);
        [p.x, p.y, 0.0]
    };
    let range = (frame.station_min, frame.station_max, frame.elevation_min, frame.elevation_max);
    let shown = shown_stations(alignment_among(document, &handles));
    let field = views::profile_field(&frame, &handles, document);
    graph(document, view_style, range, &at, &marks, &shown, &field, out);
    // The view lists each profile, followed by the style it draws that
    // profile with; without one the profile's own style applies.
    // The view's bands list profiles again; each profile draws once.
    let mut drawn: Vec<u64> = Vec::new();
    for (index, handle) in handles.iter().enumerate() {
        let Some(profile) = profile_entity(document, *handle) else {
            continue;
        };
        if drawn.contains(handle) {
            continue;
        }
        drawn.push(*handle);
        let given = handles
            .get(index + 1)
            .and_then(|h| object_arch(document, *h))
            .filter(|o| o.dxf_name == "AECC_PROFILE_STYLE")
            .map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h)));
        let profile_components =
            given.or_else(|| profile
                .decode()
                .handles
                .iter()
                .filter_map(|h| object_arch(document, *h))
                .find(|o| o.dxf_name == "AECC_PROFILE_STYLE")
                .map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h))));
        // A profile that follows a surface: the ground as it is now, open
        // where the surface is missing.
        if let Some(ground) = ground::live_ground(document, *handle) {
            let ground_style = component(document, profile_components.as_deref(), PROFILE_LINE);
            for run in ground {
                let run: Vec<[f64; 2]> = run.iter().map(|p| [p.x, p.y]).collect();
                for part in views::between(&run, frame.station_min, frame.station_max) {
                    styled(out, ground_style, part.into_iter().map(|[station, elevation]| at(station, elevation)).collect());
                }
            }
            continue;
        }
        for (piece, run) in profile.profile_pieces() {
            let index = match piece {
                ProfilePiece::Tangent => PROFILE_LINE,
                ProfilePiece::Circular => PROFILE_CURVE,
                ProfilePiece::Parabola => PROFILE_SYMMETRICAL_PARABOLA,
                ProfilePiece::AsymmetricParabola => PROFILE_ASYMMETRICAL_PARABOLA,
            };
            let piece_style = component(document, profile_components.as_deref(), index);
            for clipped in clip_to_view(&frame, &run) {
                styled(out, piece_style, clipped);
            }
        }
        // Tangents carried on to the PVI over each vertical curve.
        let extension_style = component(document, profile_components.as_deref(), PROFILE_LINE_EXTENSIONS);
        for w in profile.profile_pvis().windows(3) {
            let (a, pvi, b) = (w[0].point, w[1], w[2].point);
            let half = pvi.curve_length / 2.0;
            if half <= 0.0 {
                continue;
            }
            let p = pvi.point;
            let grade = |q: Vector2| (p.y - q.y) / (p.x - q.x);
            let run = [
                Vector2::new(p.x - half, p.y - grade(a) * half),
                p,
                Vector2::new(p.x + half, p.y + grade(b) * half),
            ];
            for clipped in clip_to_view(&frame, &run) {
                styled(out, extension_style, clipped);
            }
        }
    }
    views::parts_in_profile(&frame, &handles, document, out);
    Some(())
}

/// The Civil 3D class of `entity`, if it is one.
pub fn civil_class(entity: &EntityType) -> Option<&str> {
    match entity {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => Some(a.dxf_name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_walls_stop_at_structures() {
        let v = |x: f64, y: f64| Vector2::new(x, y);
        // A wall from x = 0 to 10 along y = 0.5, through a manhole of
        // radius 1 at the start and a box structure around the end.
        let footprints = [
            Footprint::Circle(v(0.0, 0.0), 1.0),
            Footprint::Box(v(9.0, -2.0), v(11.0, 2.0)),
        ];
        let kept = outside_footprints(v(0.0, 0.5), v(10.0, 0.5), &footprints);
        assert_eq!(kept.len(), 1);
        let (a, b) = kept[0];
        assert!((a.x - 0.75f64.sqrt()).abs() < 1e-9 && (a.y - 0.5).abs() < 1e-9);
        assert!((b.x - 9.0).abs() < 1e-9);
        assert!(footprints[0].contains(v(0.2, 0.2)) && !footprints[1].contains(v(8.0, 0.0)));
    }
}

#[cfg(test)]
mod tin_edges_tests {
    use document::classes::aec::civil::{TinSurface, TinTriangle, TinVertex};
    use document::types::Vector3;

    /// A triangulated `quads × quads` grid (2 triangles per quad, shared
    /// edges wired to the lower triangle as the renderer assumes), with every
    /// seventh triangle hidden and every eleventh deleted so visibility and
    /// the shared-edge rule both bite.
    fn grid(quads: usize) -> TinSurface {
        let at = |i: usize, j: usize| Vector3::new(i as f64, j as f64, ((i * 7 + j * 13) % 11) as f64);
        let mut vertices = Vec::new();
        for j in 0..=quads {
            for i in 0..=quads {
                let p = at(i, j);
                vertices.push(TinVertex { position: p, flags: 0, triangle: -1 });
            }
        }
        let v = |i: usize, j: usize| (j * (quads + 1) + i) as u32;
        let mut triangles = Vec::new();
        for j in 0..quads {
            for i in 0..quads {
                // A = [p0, p1, p3], B = [p0, p3, p2]; A.2 / B.0 share the
                // quad diagonal, A.1 / right B.2 and B.1 / upper A.0 the
                // quad sides.
                let hidden = (j * quads + i) % 7 == 3;
                let deleted = (j * quads + i) % 11 == 5;
                let flags = if hidden { 0x1 } else if deleted { 0x4 } else { 0 };
                triangles.push(TinTriangle { vertices: [v(i, j), v(i + 1, j), v(i + 1, j + 1)], neighbors: [-1, -1, -1], flags });
                triangles.push(TinTriangle { vertices: [v(i, j), v(i + 1, j + 1), v(i, j + 1)], neighbors: [-1, -1, -1], flags });
                let a = triangles.len() - 2;
                let b = triangles.len() - 1;
                triangles[a].neighbors[2] = b as i32;
                triangles[b].neighbors[0] = a as i32;
            }
        }
        // The quad sides: triangle `2 * (j * quads + i)` is A, `+1` B.
        let a = |i: usize, j: usize| 2 * (j * quads + i);
        let b = |i: usize, j: usize| 2 * (j * quads + i) + 1;
        for j in 0..quads {
            for i in 0..quads {
                if i + 1 < quads {
                    triangles[a(i, j)].neighbors[1] = b(i + 1, j) as i32;
                    triangles[b(i + 1, j)].neighbors[2] = a(i, j) as i32;
                }
                if j + 1 < quads {
                    triangles[b(i, j)].neighbors[1] = a(i, j + 1) as i32;
                    triangles[a(i, j + 1)].neighbors[0] = b(i, j) as i32;
                }
            }
        }
        TinSurface { vertices, triangles, corners: [0, quads as u32, v(quads, quads), v(0, quads)] }
    }

    #[test]
    fn parallel_walk_matches_the_sequential_walk_bit_for_bit() {
        let surface = grid(280); // 156,800 triangles: several parallel chunks
        let sequential = super::tin_edges_sequential(&surface);
        let parallel = super::tin_edges(&surface);
        assert_eq!(parallel.len(), sequential.len());
        let bits = |p: &[[f64; 3]]| p.iter().map(|q| q.map(f64::to_bits)).collect::<Vec<_>>();
        assert_eq!(bits(&parallel), bits(&sequential));
    }

    #[test]
    fn edges_are_emitted_once_with_nan_separators() {
        // One quad, both triangles visible: five distinct edges (the diagonal
        // is shared), each drawn once, NaN between, none before the first.
        let surface = grid(1);
        let points = super::tin_edges(&surface);
        assert_eq!(points.len(), 5 * 3 - 1);
        assert_eq!(points[0], [0.0, 0.0, 0.0]);
        let separators = points.iter().filter(|p| p[0].is_nan()).count();
        assert_eq!(separators, 4);
        // Hiding the second triangle drops its two exclusive hull edges (the
        // diagonal stays: the shared one belonged to the first); hiding both
        // drops everything.
        let mut surface = grid(1);
        surface.triangles[1].flags = 0x1;
        assert_eq!(super::tin_edges(&surface).len(), 3 * 3 - 1);
        let mut surface = grid(1);
        surface.triangles[0].flags = 0x1;
        surface.triangles[1].flags = 0x4;
        assert!(super::tin_edges(&surface).is_empty());
    }
}

/// The surface engine the drawing codec builds surface records with:
/// `ocs_tin`, set once with [`use_surface_engine`].
struct SurfaceEngine;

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

pub(super) fn engine_definition(definition: &c3d::TinDefinition) -> ocs_tin::definition::TinDefinition {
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

#[cfg(test)]
mod cogo_point_elevation_tests {
    use document::classes::aec::civil as c3d;
    use document::entities::ExtendedEntityData;
    use document::types::Vector3;
    use document::EntityType;

    /// Every height the point at `z` draws at: marker, fills and label.
    fn drawn_heights(z: f64) -> Vec<f64> {
        let mut doc = document::Document::new();
        let h = c3d::add_cogo_point(&mut doc, Some(1), Vector3::new(1000.0, 2000.0, z), Some("SPOT"), None, None).unwrap();
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("a COGO point") };
        let ExtendedEntityData::Civil(data) = &x.data else { panic!("a civil entity") };
        let out = super::decoded(data, h.value(), &doc).expect("the point draws");
        out.polylines
            .iter()
            .flat_map(|p| p.points.iter().map(|p| p[2]))
            .chain(out.fills.iter().flat_map(|f| f.tris.iter().map(|p| p[2])))
            .chain(out.texts.iter().map(|t| t.position[2]))
            .collect()
    }

    #[test]
    fn a_point_draws_at_its_elevation() {
        let heights = drawn_heights(25.3);
        assert!(!heights.is_empty(), "a marker or a label");
        assert!(heights.iter().all(|z| *z == 25.3), "{heights:?}");
    }

    #[test]
    fn a_point_below_zero_draws_below_zero() {
        assert!(drawn_heights(-1.25).iter().all(|z| *z == -1.25));
    }

    #[test]
    fn a_point_without_an_elevation_draws_at_zero() {
        assert!(drawn_heights(c3d::NO_ELEVATION).iter().all(|z| *z == 0.0));
    }
}
