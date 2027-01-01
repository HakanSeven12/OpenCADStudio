//! Civil 3D entities, drawn from the geometry their class body stores.
//!
//! The drawing's proxy graphics for these classes are only a bounding box,
//! so each kind is rebuilt from the decoded record.

mod surface;
mod grading;
mod label_groups;
mod labels;
mod panel;
mod pipes;
mod profile_view;
pub use surface::*;
pub use grading::*;
use label_groups::label_group;
pub use labels::*;
pub use panel::*;
use pipes::*;
use profile_view::*;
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
    type Built = lru::LruCache<(Key, u64), Arc<dyn Any + Send + Sync>>;
    static CACHE: OnceLock<Mutex<Built>> = OnceLock::new();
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
            NonZeroUsize::new(CIVIL_CACHE_MAX_ENTRIES).unwrap_or(NonZeroUsize::MIN),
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

/// A point of a baseline, its direction and its elevation.
type BaselinePlace = (Vector2, Vector2, f64);

/// Where the points of built stations are on a baseline. The points of one
/// station follow each other, so its place is looked for once.
struct OnBaseline<'a> {
    run: &'a BaselineRun,
    /// The station asked for last and its place.
    last: Option<(f64, Option<BaselinePlace>)>,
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
        1..=3 => format!("{d}° {m:02}'"),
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
        Some((_, points)) => Arc::clone(points),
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
    let mut cache = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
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

fn line(out: &mut Decoded, points: Vec<[f64; 3]>) {
    out.polylines.push(ProxyPolyline {
        points: Arc::new(points),
        style: ProxyStyle::default(),
    });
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

/// Plan component of a feature line style that draws the line.
const FEATURE_LINE: usize = 0;

/// The edge of `topology` that carries the edge id feature line `data`
/// keeps: a site lists its members in an order of its own, not its edges'
/// (measured: a site whose gradings added lines, the 25th line named by
/// its id is the 9th edge). `None` when the line keeps no id the topology
/// has.
pub fn feature_line_edge_at(data: &ToolsetEntity, topology: &c3d::Topology) -> Option<usize> {
    let id = data.feature_line_edge().filter(|id| *id != 0)?;
    topology.edge_ids.iter().position(|e| *e == id)
}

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
    if let Some(index) = feature_line_edge_at(data, &topology) {
        return Some((topology, index));
    }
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
mod tests;

#[cfg(test)]
mod tin_edges_tests;

#[cfg(test)]
mod cogo_point_elevation_tests;

#[cfg(test)]
mod created_tests;
