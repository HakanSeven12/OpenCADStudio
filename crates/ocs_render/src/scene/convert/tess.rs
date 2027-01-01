// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::super::*;
use crate::scene::model::wire_model::DashClosure;
pub use crate::entities::bounds::{
    civil_drawn_cache, entity_aabb_in, entity_bounds, entity_bounds_in,
};

mod entity;
mod proxy;
mod section;

pub use proxy::{proxy_preview, redraw_saved_picture};
pub(crate) use proxy::{proxy_wires, ProxyInherit};
#[cfg(test)]
pub(crate) use proxy::proxy_text_tests;
use entity::tessellate_entity_inner;
use section::section_symbol_wires;

/// Dim an already-bg-adapted colour toward the background when the entity's
/// layer is locked, so locked objects read as non-editable (they stay visible
/// and snappable). No-op for unlocked layers.
fn fade_if_locked(
    document: &document::Document,
    e: &EntityType,
    color: [f32; 4],
    bg: [f32; 4],
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> [f32; 4] {
    if view::render::layer_locked(document, e) {
        crate::scene::cache::block_cache::layer_lock_fade(color, bg, display_options)
    } else {
        color
    }
}

/// Gives a wire the plot pen of its entity. A member of an arrow block with a
/// colour of its own keeps that pen, and its colour follows the background and
/// a locked layer as the entity's does.
fn set_wire_pen(
    document: &document::Document,
    e: &EntityType,
    wire: &mut WireModel,
    aci: u8,
    bg: [f32; 4],
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) {
    let Some(own) = wire.element_color.filter(|_| !matches!(e, EntityType::MLine(_))) else {
        wire.aci = aci;
        return;
    };
    wire.aci = convert::tessellate::own_colour_index(&own);
    if !wire.selected {
        let shown = view::render::adapt_to_bg(wire.color, bg);
        wire.color = fade_if_locked(document, e, shown, bg, display_options);
    }
}

/// The points of a path, how its pattern closes around it, and its band width
/// at each point when it is wide.
pub type LinetypePath = (Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>);

/// A polyline's whole path in vertex order, as absolute points with a NaN
/// break wherever its linetype restarts (every vertex when PLINEGEN is off) —
/// the path `tessellate` splits into one wire per arc segment plus one wire of
/// the straight segments. `None` for any other entity or render form.
///
/// Also says how the pattern closes around that path, and for a wide polyline
/// gives its band width at each point of the path.
pub fn polyline_lt_path(
    document: &document::Document,
    e: &EntityType,
) -> Option<LinetypePath> {
    use convert::acad_to_render::RenderObject;
    if !matches!(e, EntityType::LwPolyline(_) | EntityType::Polyline2D(_)) {
        return None;
    }
    let rendered = convert::media_render::convert(e, document)?;
    match rendered.object {
        RenderObject::Lines(points) | RenderObject::SegmentedLines(points) => {
            let closure = convert::tessellate::dash_closure_of(
                e,
                &rendered.key_vertices,
                points.iter().copied(),
            );
            let width = convert::tessellate::polyline_band_width(e, document.header.fill_mode);
            let band = (width > 0.0).then(|| vec![width; points.len()]);
            Some((points, closure, band))
        }
        RenderObject::TaperedLines(points, widths) => {
            let plinegen = match e {
                EntityType::LwPolyline(polyline) => polyline.plinegen,
                EntityType::Polyline2D(polyline) => {
                    polyline.flags.bits()
                        & document::entities::PolylineFlags::LINETYPE_CONTINUOUS.bits()
                        != 0
                }
                _ => false,
            };
            let (points, widths) = if plinegen {
                (points, widths)
            } else {
                restart_at_vertices(&points, &widths, &rendered.key_vertices)
            };
            // A step in width breaks the band, and no fit goes round a break.
            let closure = if points.iter().any(|p| p[0].is_nan()) {
                DashClosure::Open
            } else {
                convert::tessellate::dash_closure_of(
                    e,
                    &rendered.key_vertices,
                    points.iter().copied(),
                )
            };
            Some((points, closure, Some(widths)))
        }
        _ => None,
    }
}

/// Break a tapered band's path at each interior vertex, where PLINEGEN off
/// restarts the linetype. A taper draws as one wire, so its path has no break
/// there unless the width steps.
fn restart_at_vertices(
    points: &[[f64; 3]],
    widths: &[f32],
    key_vertices: &[[f64; 3]],
) -> (Vec<[f64; 3]>, Vec<f32>) {
    let interior = key_vertices
        .get(1..key_vertices.len().saturating_sub(1))
        .unwrap_or_default();
    let mut next = 0;
    let mut out_points = Vec::with_capacity(points.len() + 2 * interior.len());
    let mut out_widths = Vec::with_capacity(points.len() + 2 * interior.len());
    for (index, (&point, &width)) in points.iter().zip(widths).enumerate() {
        out_points.push(point);
        out_widths.push(width);
        let at_vertex = interior
            .get(next)
            .is_some_and(|vertex| (0..3).all(|axis| (point[axis] - vertex[axis]).abs() < 1e-6));
        if at_vertex {
            next += 1;
            if points
                .get(index + 1)
                .is_some_and(|after| !after[0].is_nan())
            {
                out_points.extend([[f64::NAN; 3], point]);
                out_widths.extend([0.0, width]);
            }
        }
    }
    (out_points, out_widths)
}

/// The annotation ratio a complex linetype bakes in. It is walked on the CPU,
/// so it never sees the wire shader's model-space `linetype_scale` uniform:
/// outside a viewport `anno_scale` is 1/CANNOSCALEVALUE in the Model layout and
/// 1.0 on a paper sheet, exactly when the shader applies it, and MSLTSCALE turns
/// it off in both.
pub fn complex_linetype_anno(
    document: &document::Document,
    anno_scale: f32,
    viewport_lt: Option<f32>,
) -> f32 {
    if let Some(factor) = viewport_lt {
        return factor;
    }
    if anno_scale.is_finite()
        && anno_scale > 1e-9
        && crate::scene::annotative::model_linetypes_follow_annotation(document)
    {
        anno_scale
    } else {
        1.0
    }
}

/// The period used to decide whether to walk a pattern. Keep the same
/// rounding in tessellation and when comparing sheet zoom levels.
pub(in crate::scene) fn complex_lt_period(
    pattern: &crate::catalog::linetypes::ComplexLt,
    scale: f32,
) -> f64 {
    use crate::catalog::linetypes::LtSegment;
    pattern
        .segments
        .iter()
        .map(|s| match s {
            LtSegment::Dash(l) | LtSegment::Space(l) => f64::from((l * scale).abs()),
            _ => 0.0,
        })
        .sum()
}

/// Walk a complex linetype along an absolute path. A NaN break starts the
/// pattern over (PLINEGEN off: at every vertex), and each run is end-aligned on
/// its own length, the "A" alignment: it begins and ends with a dash, and a run
/// shorter than one pattern is drawn solid.
///
/// `None` when there is nothing to walk (pattern blow-up guard, or a path with
/// no length): the caller draws the path some other way.
#[allow(clippy::too_many_arguments)]
pub fn walk_complex_linetype(
    name: &str,
    path: &[[f64; 3]],
    linetype: &crate::catalog::linetypes::ComplexLt,
    scale: f32,
    closure: DashClosure,
    color: [f32; 4],
    selected: bool,
    line_weight_px: f32,
    band: Option<&[f32]>,
) -> Option<Vec<WireModel>> {
    let band = band.filter(|band| band.len() == path.len());
    // A closed path takes its pattern from its own start: for a polyline the
    // walk goes round from the second vertex, back to it.
    let rotated: Vec<[f64; 3]>;
    let rotated_band: Option<Vec<f32>>;
    let (path, closed, band) = match closure {
        DashClosure::Open => (path, false, band),
        DashClosure::Curve => (path, true, band),
        DashClosure::Polyline { start } => {
            let start = (start as usize).min(path.len().saturating_sub(1));
            rotated = path[start..]
                .iter()
                .chain(path.iter().skip(1).take(start))
                .copied()
                .collect();
            rotated_band = band.map(|band| {
                band[start..]
                    .iter()
                    .chain(band.iter().skip(1).take(start))
                    .copied()
                    .collect::<Vec<f32>>()
            });
            (rotated.as_slice(), true, rotated_band.as_deref())
        }
    };
    // A polyline's runs are walked one by one, each under the per-run repeat
    // cap, so the whole path is checked here: past the budget, draw it solid.
    let total: f64 = path
        .split(|p| p[0].is_nan())
        .map(|run| {
            run.windows(2)
                .map(|w| {
                    let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
                    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
                })
                .sum::<f64>()
        })
        .sum();
    if text::complex_lt::exceeds_repeat_budget(linetype, scale, total) {
        return None;
    }
    let mut wires = Vec::new();
    let mut next_run = 0;
    for run in path.split(|p| p[0].is_nan()) {
        let run_band = band.map(|band| &band[next_run..next_run + run.len()]);
        next_run += run.len() + 1;
        let length: f64 = run
            .windows(2)
            .map(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .sum();
        if length <= 1e-9 {
            continue;
        }
        // Walk the dash / glyph layout in a local frame so `apply_along`'s f32
        // math stays precise, then lift each wire back to world DS.
        let origin = run[0];
        let local: Vec<[f32; 3]> = run
            .iter()
            .map(|a| {
                [
                    (a[0] - origin[0]) as f32,
                    (a[1] - origin[1]) as f32,
                    (a[2] - origin[2]) as f32,
                ]
            })
            .collect();
        let look = text::complex_lt::Look {
            name,
            color,
            selected,
            line_weight_px,
        };
        let mut run_wires = if closed {
            text::complex_lt::apply_closed(
                look,
                &local,
                linetype,
                scale,
                run_band,
            )
        } else {
            text::complex_lt::apply_along(
                look,
                &local,
                linetype,
                scale,
                Some(length as f32),
                run_band,
            )
        };
        if run_wires.is_empty() {
            return None;
        }
        for wire in &mut run_wires {
            convert::tessellate::shift_wire_to_world(wire, origin);
        }
        wires.append(&mut run_wires);
    }
    (!wires.is_empty()).then_some(wires)
}

/// An MLINE element's wire as drawn: its complex linetype walked along it, the
/// wire as it is otherwise.
fn walk_mline_element(
    document: &document::Document,
    layer: &str,
    wire: WireModel,
    scale: f32,
    viewport: Option<Handle>,
) -> Vec<WireModel> {
    let linetype = wire.element_linetype.as_deref().and_then(|element| {
        crate::catalog::linetypes::resolve_complex_lt(
            document,
            crate::entities::mline::element_linetype_name(document, layer, element, viewport),
        )
    });
    let Some(linetype) = linetype else {
        return vec![wire];
    };
    let path: Vec<[f64; 3]> = (0..wire.points.len())
        .map(|index| {
            let p = wire.points[index];
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            [
                p[0] as f64 + low[0] as f64,
                p[1] as f64 + low[1] as f64,
                p[2] as f64 + low[2] as f64,
            ]
        })
        .collect();
    let Some(mut pieces) = walk_complex_linetype(
        &wire.name,
        &path,
        &linetype,
        scale,
        DashClosure::Open,
        wire.color,
        wire.selected,
        wire.line_weight_px,
        None,
    ) else {
        return vec![wire];
    };
    for piece in &mut pieces {
        piece.aci = wire.aci;
    }
    // The element's first wire carries the entity's snaps and vertices.
    pieces[0].set_snap_pts(wire.iter_snap_points().collect());
    pieces[0].key_vertices = wire.key_vertices.clone();
    pieces
}

#[derive(Clone, Copy)]
pub struct BlockObjectStyle {
    pub color: [f32; 4],
    pub aci: u8,
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
    /// The INSERT's own layer style — layer-0 inheritance target for children.
    pub layer: view::render::InheritStyle,
    /// Colour index of the insert's own layer, for a layer-0 child.
    pub layer_aci: u8,
    pub layer_plottable: bool,
}

pub struct ExpandedBlockObject {
    pub wires: Vec<WireModel>,
    pub style: BlockObjectStyle,
    pub is_xref: bool,
}

#[derive(Clone, Copy, Default)]
pub struct BlockObjectOptions {
    pub suppress_root_points: bool,
    pub apply_xclip: bool,
    pub scale_policy: crate::scene::BlockScalePolicy,
    /// The ratio from [`complex_linetype_anno`]. `None` draws at drawing length.
    pub complex_lt_anno: Option<f32>,
}

fn block_object_style(
    document: &document::Document,
    insert: &document::entities::Insert,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> BlockObjectStyle {
    use crate::scene::cache::block_cache::layer_lock_fade;
    let common = &insert.common;
    let (color, pattern_length, pattern, line_weight_px, aci) =
        view::render::render_style_for_common_viewport(document, common, active_viewport);
    let (pattern_length, pattern) =
        view::render::insert_pattern_for_children(common, pattern_length, pattern);
    let mut layer =
        view::render::layer_render_style_viewport(document, &common.layer, active_viewport);
    let layer_record = document.layers.get(&common.layer);
    let locked = layer_record.is_some_and(|l| l.is_locked());
    layer.color = view::render::adapt_to_bg(layer.color, bg_color);
    if locked {
        layer.color = layer_lock_fade(layer.color, bg_color, display_options);
    }
    let layer_aci = layer_record
        .and_then(|layer| match &layer.color {
            document::types::Color::Index(index) => Some(*index),
            _ => None,
        })
        .unwrap_or(0);
    let layer_plottable = layer_record.map(|layer| layer.is_plottable).unwrap_or(true);
    let mut color = view::render::adapt_to_bg(color, bg_color);
    if locked {
        color = layer_lock_fade(color, bg_color, display_options);
    }
    BlockObjectStyle {
        color,
        aci,
        pattern_length,
        pattern,
        line_weight_px,
        layer,
        layer_aci,
        layer_plottable,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn expand_block_object(
    document: &document::Document,
    insert: &document::entities::Insert,
    owner: Handle,
    selected: bool,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    pslt_factor: f32,
    options: BlockObjectOptions,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> ExpandedBlockObject {
    let style = block_object_style(document, insert, active_viewport, bg_color, display_options);
    let fallback_depths = crate::scene::slot_table::DrawDepthMap::default();
    let mut fallback_cache = None;
    let resolved = block_cache.and_then(|cache| cache.defn(&insert.block_name).map(|d| (cache, d)));
    let (cache, defn) = match resolved {
        Some(pair) => pair,
        None => {
            let mut built = cache::block_cache::BlockCache::build_for_block(
                document,
                &insert.block_name,
                cache::block_cache::BlockBuild {
                    anno_scale,
                    annotation_scale_handle,
                    all_visible: true,
                    bg_color,
                    viewport: active_viewport,
                    depth_map: &fallback_depths,
                    display_options,
                },
            );
            if let Some(resident) = block_cache {
                built.text_halos = resident.text_halos.clone();
            }
            let cache_ref = fallback_cache.insert(built);
            let Some(defn) = cache_ref.defn(&insert.block_name) else {
                return ExpandedBlockObject {
                    wires: Vec::new(),
                    style,
                    is_xref: false,
                };
            };
            (cache_ref as &cache::block_cache::BlockCache, defn)
        }
    };
    let is_xref = defn.is_xref;
    let clip = if options.apply_xclip {
        pick::xclip::insert_spatial_filter(document, insert).and_then(|filter| {
            let transform = crate::scene::render_graph::insert_transform_with_policy(
                document,
                insert,
                anno_scale,
                options.scale_policy,
            );
            let clip = pick::xclip::Clip::of_reference(document, insert, &transform)?;
            Some((filter, transform, clip))
        })
    } else {
        None
    };
    let mut wires = cache::block_cache::expand_insert_with_clip(
        document,
        cache,
        defn,
        insert,
        owner,
        style.color,
        style.aci,
        style.pattern_length,
        style.pattern,
        style.line_weight_px,
        style.layer,
        style.layer_aci,
        style.layer_plottable,
        selected,
        pslt_factor,
        view_aabb,
        world_per_pixel,
        is_xref,
        bg_color,
        anno_scale,
        options.scale_policy,
        options.suppress_root_points,
        options.complex_lt_anno.unwrap_or(1.0),
        display_options,
        clip.as_ref().map(|(_, _, clip)| clip),
    )
    .unwrap_or_default();

    if let Some((filter, transform, clip)) = clip {
        for wire in &mut wires {
            if let Some(instance) = wire.render_instance.as_deref_mut() {
                instance.source_id =
                    cache.clipped_source_id(instance.source_id, &clip, instance.translation);
            }
        }
        let frame_mode = crate::scene::frame::mode(
            document,
            crate::scene::frame::FrameKind::Xclip,
            crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME,
        );
        let outline = pick::xclip::clip_outline_world(document, filter, &transform);
        if clip.is_area() {
            let mut frame = pick::xclip::frame_wire(
                outline.ring(),
                owner.value().to_string(),
                style.color,
                selected,
                style.line_weight_px,
            );
            frame.display_visible = frame_mode != 0;
            frame.plot_visible = frame_mode == 1;
            wires.push(frame);
        }
    }

    ExpandedBlockObject {
        wires,
        style,
        is_xref,
    }
}

/// The walked complex linetypes of the block reference `entity`, as
/// [`tessellate_entity`] draws them unselected, made on any thread
/// (`block_cache::insert_walks`).
#[allow(clippy::too_many_arguments)]
pub fn reference_walks(
    document: &document::Document,
    entity: &EntityType,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    block_cache: &std::sync::Arc<cache::block_cache::BlockCache>,
    viewport_lt: &crate::scene::viewport_walk::ViewportLt,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Option<cache::block_cache::InsertWalks> {
    let contextual = crate::scene::annotative::entity_for_annotation_context(
        document,
        entity,
        annotation_scale_handle,
    );
    let EntityType::Insert(insert) = contextual.as_ref() else {
        return None;
    };
    let style = block_object_style(document, insert, active_viewport, bg_color, display_options);
    let walks = cache::block_cache::insert_walks(
        document,
        block_cache,
        insert,
        insert.common.handle,
        style.color,
        style.aci,
        style.pattern_length,
        style.pattern,
        style.line_weight_px,
        style.layer,
        style.layer_aci,
        style.layer_plottable,
        bg_color,
        anno_scale,
        complex_linetype_anno(document, anno_scale, Some(viewport_lt.factor)),
        display_options,
    )?;
    let transform = crate::scene::render_graph::insert_transform_with_policy(
        document,
        insert,
        anno_scale,
        crate::scene::BlockScalePolicy::default(),
    );
    let Some(clip) = pick::xclip::Clip::of_reference(document, insert, &transform) else {
        return Some(walks);
    };
    let cache = std::sync::Arc::clone(block_cache);
    Some(Box::new(move || {
        let mut wires = walks();
        clip.clip_wires(&mut wires);
        for wire in &mut wires {
            if let Some(instance) = wire.render_instance.as_deref_mut() {
                instance.source_id =
                    cache.clipped_source_id(instance.source_id, &clip, instance.translation);
            }
        }
        wires
    }))
}

// ── Parallel tessellation free function ──────────────────────────────────────
//
// Takes only the `Send + Sync` data needed for tessellation so that
// `wires_for_block` can dispatch work across rayon's thread pool without
// requiring `Scene` (which contains `Rc<RefCell<...>>` and is `!Send`) to
// cross thread boundaries.

/// Tessellate a synthesised dimension-text entity through `tessellate_entity`
/// so it picks up the standard text LOD ladder (baseline / greek / full),
/// then re-color the returned wires with the dimension's resolved text colour
/// (so DIMCLRT / DIMSTYLE colours win over the synthetic Text's defaults).
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity_dim_text(
    document: &document::Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    e: &EntityType,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    text_color: [f32; 4],
    reference_only: &HashSet<Handle>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    let mut wires = tessellate_entity(
        document,
        selected,
        active_viewport,
        bg_color,
        anno_scale,
        None,
        e,
        None,
        view_aabb,
        world_per_pixel,
        None,
        reference_only,
        display_options,
    );
    for w in &mut wires {
        // Synth dim text carries no real entity colour — paint everything
        // (including greek-LOD fill tris which read `wire.color`) with the
        // dim's text colour. Selection highlight already baked in by
        // tessellate_entity, so leave that alone.
        if !w.selected {
            w.color = text_color;
        }
    }
    wires
}
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity(
    document: &document::Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    e: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<&crate::scene::viewport_walk::ViewportLt>,
    reference_only: &HashSet<Handle>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    let mut wires = tessellate_entity_inner(
        document,
        selected,
        active_viewport,
        bg_color,
        anno_scale,
        annotation_scale_handle,
        e,
        block_cache,
        view_aabb,
        world_per_pixel,
        viewport_lt,
        reference_only,
        display_options,
    );

    // On a locked layer the base colour is already faded (`fade_if_locked`);
    // a glyph run in a colour of its own (an inline `\C`) fades too. A block
    // reference's members are faded where they are expanded (`block_cache`).
    if view::render::layer_locked(document, e) && !matches!(e, EntityType::Insert(_)) {
        for wire in &mut wires {
            let base = [wire.color[0], wire.color[1], wire.color[2]];
            for vertex in &mut wire.text_verts {
                if [vertex.color[0], vertex.color[1], vertex.color[2]] != base {
                    vertex.color =
                        crate::scene::cache::block_cache::layer_lock_fade(vertex.color, bg_color, display_options);
                }
            }
        }
    }

    let layer_plottable = document
        .layers
        .get(&e.common().layer)
        .map(|layer| layer.is_plottable)
        .unwrap_or(true);

    if !layer_plottable {
        for wire in &mut wires {
            wire.plot_visible = false;
        }
    }

    // Reference-only entities (API v9) render and snap normally but must not
    // be picked by the built-in edit paths; the pick-side wire filters in
    // `scene::pick::hit_test` and the selection-gather retains consume the
    // flag. The stamp is driven by the scene's in-memory designation set —
    // outside `Scene` this stays pure data, so the parallel tessellation
    // workers only need the handle set, not scene access.
    if reference_only.contains(&e.common().handle) {
        for wire in &mut wires {
            wire.reference_only = true;
        }
    }

    if crate::scene::block_construction::is_construction(e.common()) {
        crate::scene::block_construction::style_wires(&mut wires);
    }

    wires
}
// Build the 4 OBB corners (CCW: bl, br, tr, tl) of a Text / MText entity
// in its **native frame** — for top-level entities this is world coords,
// for block-defn subs it's block-local. No offset/transform applied.
// Width is approximated from glyph height × character count (TEXT) or
// from `rectangle_width` (MTEXT). Returns `None` for non-text entities.
//
// `mtext_lines_override` lets the caller plug in a wrap-aware line count
// (from `text_support::mtext_line_count`). Without it, MText's OBB
// height collapses to a single line when the file omits `rectangle_height`,
// which makes downstream per-line LOD math degenerate.

/// Build a "low-LOD stub" wire for an entity that would otherwise be culled
/// to nothing — the entity's AABB diagonal as a 2-point segment, plus the
/// AABB itself so window / crossing selection picks the entity up. The
/// stored `selected` flag tracks across zoom levels so highlight visuals
/// don't disappear when the LOD level changes. See #19.
fn lod_stub_wire(
    name: String,
    color: [f32; 4],
    selected: bool,
    aci: u8,
    aabb: [f32; 4],
    z_min: f32,
    z_max: f32,
) -> WireModel {
    let [ax, ay, bx, by] = aabb;
    let cx = (ax + bx) * 0.5;
    let cy = (ay + by) * 0.5;
    let cz = (z_min + z_max) * 0.5;
    // Mirror what tessellate.rs does for the non-stub paths: bake the
    // selection-highlight colour into the wire so a re-tessellate triggered
    // by a zoom-induced LOD change keeps the entity highlighted. Without
    // this swap the wire's `selected` flag is true but its colour stays at
    // the entity's own hue, so the user sees the highlight vanish at the
    // LOD boundary. #19.
    let stored_color = if selected { WireModel::SELECTED } else { color };
    WireModel {
        name: name.into(),
        color: stored_color,
        selected,
        aci,
        aabb,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            // Diagonal of the entity's 3D AABB so depth tests against
            // shaded / hidden-line geometry are correct — the stub doesn't
            // flatten to z=0 and pop in front of objects that sit at a
            // different elevation. 2D entities (text fallbacks) pass
            // z_min = z_max = 0 to keep the historical behaviour.
            points: vec![[ax, ay, z_min], [bx, by, z_max]].into(),
            key_vertices: vec![[cx as f64, cy as f64, cz as f64]],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Sub-pixel LOD stub for 3D entities. Emits the entity's 3D AABB as a
/// 12-edge cube so the geometry occupies the same screen footprint and
/// depth range as the full tessellation, just with a tiny constant cost
/// (12 line segments). Without this, the diagonal stub used by
/// `lod_stub_wire` cuts off at two opposite bbox corners and drifts
/// visibly when the camera crosses the LOD threshold.
fn lod_stub_wire_3d(
    name: String,
    color: [f32; 4],
    selected: bool,
    aci: u8,
    aabb: [f32; 4],
    z_min: f32,
    z_max: f32,
) -> WireModel {
    let [x0, y0, x1, y1] = aabb;
    let (z0, z1) = if z_min <= z_max {
        (z_min, z_max)
    } else {
        (z_max, z_min)
    };
    let p = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    // 12 edges = 4 bottom-face + 4 top-face + 4 vertical connectors.
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut points: Vec<[f32; 3]> = Vec::with_capacity(EDGES.len() * 3);
    for (a, b) in EDGES {
        if !points.is_empty() {
            points.push([f32::NAN; 3]);
        }
        points.push(p[a]);
        points.push(p[b]);
    }
    let stored_color = if selected { WireModel::SELECTED } else { color };
    WireModel {
        name: name.into(),
        color: stored_color,
        selected,
        aci,
        aabb,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: points.into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Tessellate each visible AttributeEntity attached to an Insert and append
/// the resulting wires. AttributeEntity positions are already in WCS — the
/// INSERT only stamps the geometry once, attribute text sits at the world
/// position recorded on each ATTRIB. See #20.
#[allow(clippy::too_many_arguments)]
/// World-space XY AABB of a wire computed from its own points (double-single
/// `points + points_low` sum = absolute world, matching `wire_in_range`'s
/// `cursor_world`). Used as a fallback when an entity's `bounding_box()` is
/// degenerate/unimplemented (`entity_aabb` → `UNBOUNDED`), so the wire still
/// gets a real, cullable box instead of never being pre-rejected during snap.
pub fn wire_points_aabb(w: &WireModel) -> [f32; 4] {
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    let mut any = false;
    for (i, p) in w.points.iter().enumerate() {
        let lo = w.points_low.get(i).unwrap_or([0.0; 3]);
        let (x, y) = (p[0] + lo[0], p[1] + lo[1]);
        if x.is_finite() && y.is_finite() {
            min[0] = min[0].min(x);
            min[1] = min[1].min(y);
            max[0] = max[0].max(x);
            max[1] = max[1].max(y);
            any = true;
        }
    }
    if any {
        [min[0], min[1], max[0], max[1]]
    } else {
        WireModel::UNBOUNDED_AABB
    }
}

/// Assign `entity_box` as `w`'s cullable box, widened to cover the wire's
/// actual tessellated geometry and pick-only geometry.
///
/// `entity_aabb`'s box comes from document's `bounding_box()`, which for a
/// polyline is often the box of its stored vertices — it may know nothing about
/// bulge arcs between them, the band a width paints around them, or the wall a
/// thickness extrudes. Hit-testing rejects on this box before it looks at the
/// wire segments or `pick_tris`, so a box that stops short of the drawn geometry
/// makes that geometry silently unpickable.
pub fn set_wire_aabb(w: &mut WireModel, entity_box: [f32; 4]) {
    let mut out = if entity_box == WireModel::UNBOUNDED_AABB {
        wire_points_aabb(w)
    } else {
        entity_box
    };

    let mut extend = |p: [f32; 3], lo: [f32; 3]| {
        let (x, y) = (p[0] + lo[0], p[1] + lo[1]);
        if x.is_finite() && y.is_finite() {
            if out == WireModel::UNBOUNDED_AABB {
                out = [x, y, x, y];
            } else {
                out[0] = out[0].min(x);
                out[1] = out[1].min(y);
                out[2] = out[2].max(x);
                out[3] = out[3].max(y);
            }
        }
    };

    for (i, &p) in w.points.iter().enumerate() {
        extend(p, w.points_low.get(i).unwrap_or([0.0; 3]));
    }
    for (i, &p) in w.pick_tris.iter().enumerate() {
        extend(p, w.pick_tris_low.get(i).copied().unwrap_or([0.0; 3]));
    }
    // The entity's snap points ride one wire, which may be only one piece of
    // it (a polyline drawn per segment): its box must reach them, or a snap
    // on another piece — an arc segment's quadrant — is never tried.
    let split = |x: f64| {
        let high = x as f32;
        [high, (x - high as f64) as f32]
    };
    let points = w
        .snap_pts
        .iter()
        .map(|(p, _)| [p.x, p.y])
        .chain(w.key_vertices.iter().map(|p| [p[0], p[1]]))
        .collect::<Vec<_>>();
    for [x, y] in points {
        let ([xh, xl], [yh, yl]) = (split(x), split(y));
        extend([xh, yh, 0.0], [xl, yl, 0.0]);
    }

    w.aabb = out;
}

#[cfg(test)]
mod ellipse_bounds_tests {
    use super::*;

    fn ellipse(start: f64, end: f64) -> document::EntityType {
        let el = document::entities::Ellipse {
            center: document::types::Vector3::new(0.0, 0.0, 0.0),
            major_axis: document::types::Vector3::new(10.0, 0.0, 0.0),
            normal: document::types::Vector3::new(0.0, 0.0, 1.0),
            minor_axis_ratio: 0.3,
            start_parameter: start,
            end_parameter: end,
            ..Default::default()
        };
        document::EntityType::Ellipse(Box::new(el))
    }

    #[test]
    fn full_ellipse_uses_minor_axis() {
        let (min, max) = entity_bounds(&ellipse(0.0, std::f64::consts::TAU));
        assert!((min[0] + 10.0).abs() < 1e-9 && (max[0] - 10.0).abs() < 1e-9);
        assert!((min[1] + 3.0).abs() < 1e-9 && (max[1] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn quarter_arc_covers_only_its_sweep() {
        let (min, max) = entity_bounds(&ellipse(0.0, std::f64::consts::FRAC_PI_2));
        assert!(min[0].abs() < 1e-9 && (max[0] - 10.0).abs() < 1e-9);
        assert!(min[1].abs() < 1e-9 && (max[1] - 3.0).abs() < 1e-9);
    }
}

/// AABB of `e` in WCS f64 (no world_offset subtraction). `None` for
/// entities whose `bounding_box()` returned the degenerate default
/// (which `entity_aabb` collapses to `UNBOUNDED_AABB`). Quadtree
/// indexing uses this so changing `world_offset` doesn't invalidate
/// the index.
pub fn entity_world_aabb_f64(e: &document::EntityType) -> Option<[f64; 4]> {
    let (min, max) = entity_bounds(e);
    let (xmin, ymin, xmax, ymax) = (min[0], min[1], max[0], max[1]);
    if xmin == xmax && ymin == ymax {
        return None;
    }
    if !xmin.is_finite() || !ymin.is_finite() || !xmax.is_finite() || !ymax.is_finite() {
        return None;
    }
    Some([xmin, ymin, xmax, ymax])
}

/// True if `e` is a type the quadtree should skip. `Insert` and
/// `Viewport` are sized only after extra transformation; tessellation
/// already handles them via dedicated code paths. `Block`/`BlockEnd`
/// are block-defn sentinels with no geometry.
pub fn is_unindexable_entity(e: &document::EntityType) -> bool {
    use document::EntityType as E;
    matches!(
        e,
        E::Insert(_) | E::Viewport(_) | E::Block(_) | E::BlockEnd(_)
    )
}

#[cfg(test)]
mod viewport_colour_tests {
    use super::*;

    /// A border was 1.5 px wide, solid and without a pen, whatever the
    /// viewport and its layer said, so a sheet printed it too thick and a
    /// plot style table could not reach it.
    #[test]
    fn a_viewport_border_draws_in_its_own_lineweight_linetype_and_pen() {
        use document::types::{Color, LineWeight};
        let mut document = document::Document::new();
        let mut dashed = document::tables::LineType::new("DASHED");
        dashed.handle = document.allocate_handle();
        dashed.add_element(document::tables::linetype::LineTypeElement::dash(2.0));
        dashed.add_element(document::tables::linetype::LineTypeElement::space(1.0));
        dashed.pattern_length = 3.0;
        document.line_types.add(dashed).unwrap();
        let layer = document.layers.get_mut("0").unwrap();
        layer.color = Color::Index(3);
        layer.line_type = "DASHED".into();
        let border = |weight: LineWeight, active: bool| {
            let mut viewport = document::entities::Viewport::new();
            viewport.id = 2;
            viewport.common.handle = Handle::new(0x500);
            viewport.common.line_weight = weight;
            let entity = EntityType::Viewport(Box::new(viewport));
            let wires = tessellate_entity(
                &document,
                &HashSet::default(),
                active.then_some(Handle::new(0x500)),
                [1.0; 4],
                1.0,
                None,
                &entity,
                None,
                None,
                None,
                None,
                &HashSet::default(),
                Default::default(),
            );
            let wire = &wires[0];
            (wire.line_weight_px, wire.pattern_length(), wire.aci)
        };
        let thin = border(LineWeight::Value(0), false);
        let thick = border(LineWeight::Value(100), false);
        assert!(thin.0 < 0.5 && thick.0 > 3.0, "{thin:?} {thick:?}");
        assert!(thin.1 > 0.0, "the layer's dashes: {thin:?}");
        assert_eq!(thin.2, 3, "the layer's pen");
        assert_eq!(border(LineWeight::Value(100), true).0, 1.5, "the active one keeps its mark");
    }

    #[test]
    fn inactive_viewport_frame_uses_entity_and_layer_colour() {
        use document::types::Color;
        let mut document = document::Document::new();
        document.layers.get_mut("0").unwrap().color = Color::Rgb {
            r: 51,
            g: 102,
            b: 153,
        };
        for locked in [false, true] {
            for (color, expected) in [
                (Color::ByLayer, [0.2, 0.4, 0.6, 1.0]),
                (
                    Color::Rgb {
                        r: 153,
                        g: 51,
                        b: 102,
                    },
                    [0.6, 0.2, 0.4, 1.0],
                ),
            ] {
                let mut viewport = document::entities::Viewport::new();
                viewport.id = 2;
                viewport.common.handle = document.allocate_handle();
                viewport.common.color = color;
                viewport.status.locked = locked;
                let entity = EntityType::Viewport(Box::new(viewport));
                let wires = tessellate_entity(
                    &document,
                    &HashSet::default(),
                    None,
                    [1.0; 4],
                    1.0,
                    None,
                    &entity,
                    None,
                    None,
                    None,
                    None,
                    &HashSet::default(),
                    Default::default(),
                );
                assert!(!wires.is_empty());
                assert!(
                    wires.iter().all(|wire| wire
                        .color
                        .iter()
                        .zip(expected)
                        .all(|(actual, expected)| (actual - expected).abs() < 1e-6)),
                    "locked={locked}: {:?}",
                    wires[0].color
                );
            }
        }
    }
}
