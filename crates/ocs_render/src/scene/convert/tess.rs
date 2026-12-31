// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::super::*;
use crate::scene::model::wire_model::DashClosure;
pub use crate::entities::bounds::{
    civil_drawn_cache, entity_aabb_in, entity_bounds, entity_bounds_in,
};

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
) -> Option<(Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>)> {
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
        let mut run_wires = if closed {
            text::complex_lt::apply_closed(
                name,
                &local,
                linetype,
                scale,
                color,
                selected,
                line_weight_px,
                run_band,
            )
        } else {
            text::complex_lt::apply_along(
                name,
                &local,
                linetype,
                scale,
                color,
                selected,
                line_weight_px,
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
    aci: u8,
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
    pub layer: view::render::InheritStyle,
    layer_aci: u8,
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
                anno_scale,
                annotation_scale_handle,
                true,
                bg_color,
                active_viewport,
                &fallback_depths,
                display_options,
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

/// The section mark's viewing direction (paper-space, unit), derived entirely
/// from the decoded model-documentation view graph:
///
/// 1. `symbol.view_rep_handle` → the parent view's `AcDbViewRep`.
/// 2. The parent's refs name the section view's `AcDbViewRep` (any ref that
///    owns an `AcDbViewRepSectionDefinition`), falling back to the document's
///    section views.
/// 3. Each view's refs include its `AcDbViewBorder` entity, which carries the
///    view's *active* viewport — the entity holding the real camera.
/// 4. The section camera's sight (−view_direction) is projected onto the parent
///    camera's right/up basis (same convention as `camera_from_view`), giving
///    the on-paper arrow direction.
///
/// `None` when any link is missing (DXF files, older DWGs) — the caller then
/// falls back to a geometric heuristic.
fn section_arrow_dir_from_views(
    document: &document::Document,
    s: &document::entities::SectionSymbol,
) -> Option<[f64; 2]> {
    use document::types::Handle as AHandle;
    if s.view_rep_handle.is_null() {
        return None;
    }
    // A view's active viewport, via its border entity among the ViewRep refs.
    let border_vp = |h: &AHandle| -> Option<AHandle> {
        match document.get_entity(*h)? {
            EntityType::ViewBorder(b) if !b.active_viewport.is_null() => Some(b.active_viewport),
            _ => None,
        }
    };
    let parent_vr = s.view_rep_handle;
    let parent_refs = document.view_rep_refs.get(&parent_vr)?;
    let parent_vp_h = parent_refs.iter().find_map(border_vp)?;
    let sect_vr = parent_refs
        .iter()
        .find(|h| **h != parent_vr && document.section_view_reps.contains(h))
        .or_else(|| document.section_view_reps.iter().find(|&&h| h != parent_vr))
        .copied()?;
    let sect_refs = document.view_rep_refs.get(&sect_vr)?;
    let sect_vp_h = sect_refs.iter().find_map(border_vp)?;

    let viewport = |h: &AHandle| {
        document.entities().find_map(|e| match e {
            EntityType::Viewport(v) if v.common.handle == *h => Some(v),
            _ => None,
        })
    };
    let pvp = viewport(&parent_vp_h)?;
    let svp = viewport(&sect_vp_h)?;

    // Section sight: view_direction points target→camera, sight is its inverse.
    let sight = -glam::DVec3::new(
        svp.view_direction.x,
        svp.view_direction.y,
        svp.view_direction.z,
    )
    .try_normalize()?;

    // Parent camera basis — the same yaw/pitch/roll convention the viewport
    // renderer uses (`camera_from_view`), so the arrow lands exactly where the
    // view content does.
    let vd = glam::Vec3::new(
        pvp.view_direction.x as f32,
        pvp.view_direction.y as f32,
        pvp.view_direction.z as f32,
    )
    .normalize_or(glam::Vec3::Z);
    let pitch = vd.z.clamp(-1.0, 1.0).asin();
    let yaw = if vd.x.abs() < 1e-6 && vd.y.abs() < 1e-6 {
        0.0_f32
    } else {
        vd.x.atan2(-vd.y)
    };
    let rotation = view::camera::yaw_pitch_to_quat(yaw, pitch, -(pvp.twist_angle as f32));
    let right = (rotation * glam::Vec3::X).as_dvec3();
    let up = (rotation * glam::Vec3::Y).as_dvec3();

    let d = glam::DVec2::new(sight.dot(right), sight.dot(up));
    let len = d.length();
    (len > 1e-6).then(|| [d.x / len, d.y / len])
}

/// Build the display wires for a decoded `AcDbSectionSymbol` (the "A-A" cut
/// mark on a Model-Documentation view), styled from its `AcDbSectionViewStyle`.
///
/// Everything drawn here is decoded from the file:
/// - Endpoints, end-tick lengths and the identifier come from the symbol.
/// - Whether the full cutting line is drawn (`show_plane_line` — off gives the
///   familiar broken line), the end segments (`show_end_lines`), the arrows
///   (`show_arrows`), and all sizes come from the section-view style's flags.
/// - The arrowhead shape resolves through the style's arrow block handle via
///   the shared dimension/leader arrow table (`arrow_from_block`); a null
///   handle is the standard ClosedFilled default.
/// - The arrow direction comes from the view graph
///   ([`section_arrow_dir_from_views`]); only when that chain is unavailable
///   does it fall back to the 90°-CCW rotation of END-A→END-B.
fn section_symbol_wires(
    document: &document::Document,
    s: &document::entities::SectionSymbol,
    style: Option<&document::entities::SectionViewStyle>,
    h: Handle,
    color: [f32; 4],
    sel: bool,
    lw_px: f32,
) -> Vec<WireModel> {
    use crate::scene::convert::tessellate::{
        append_arrow, arrow_from_block, own_colour_arrow_wires, ArrowKind, DimGeom,
    };

    let nan = [f64::NAN; 3];
    let (ax, ay) = (s.end_a[0], s.end_a[1]);
    let (bx, by) = (s.end_b[0], s.end_b[1]);
    // Unit along the cut, pointing from END-B toward END-A (each end's tick
    // extends *outward*, away from the other end).
    let (dx, dy) = (ax - bx, ay - by);
    let clen = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (ux, uy) = (dx / clen, dy / clen);
    // Viewing direction: from the decoded view graph when the chain resolves,
    // else the 90°-CCW rotation of (END-A → END-B).
    let [vx, vy] = section_arrow_dir_from_views(document, s).unwrap_or_else(|| {
        let (vx0, vy0) = (ay - by, bx - ax);
        let vlen = (vx0 * vx0 + vy0 * vy0).sqrt().max(1e-9);
        [vx0 / vlen, vy0 / vlen]
    });

    let (show_arrows, show_plane_line, show_end_lines, arrow_size, arrow_ext, label_h) = match style
    {
        Some(st) => (
            st.show_arrows,
            st.show_plane_line,
            st.show_end_lines,
            st.arrow_size,
            st.arrow_extension,
            st.label_height,
        ),
        None => {
            let t = s.tick_a.abs().max(s.tick_b.abs());
            (
                true,
                false,
                true,
                (t * 0.66).max(2.5),
                t.max(5.0),
                t.max(2.5),
            )
        }
    };
    // Arrowhead via the shared dimension/leader arrow table: the style's arrow
    // block handle (null → ClosedFilled), sized from the style.
    let arrow_kind = match style {
        Some(st) if st.arrow_start_handle != 0 => arrow_from_block(
            document,
            document::types::Handle::from(st.arrow_start_handle),
            arrow_size as f32,
        ),
        _ => ArrowKind::Triangle {
            size: arrow_size as f32,
            filled: true,
            size_mul: 1.0,
        },
    };

    let mut lines: Vec<[f64; 3]> = Vec::new();
    let mut fill: Vec<[f64; 3]> = Vec::new();
    let mut coloured: Vec<WireModel> = Vec::new();

    // Full cutting-plane line through the view, only when the style asks.
    if show_plane_line {
        lines.push([bx, by, 0.0]);
        lines.push([ax, ay, 0.0]);
    }

    // Each end: (endpoint, tick length, outward sign along the cut).
    for (ex, ey, tick, osign) in [
        (ax, ay, s.tick_a.abs(), 1.0),
        (bx, by, s.tick_b.abs(), -1.0),
    ] {
        let (ox, oy) = (ux * osign, uy * osign); // outward along the cut
        let tip = [ex + ox * tick, ey + oy * tick, 0.0]; // outer tick tip
                                                         // End segment: the short drawn extension past the end (the "broken"
                                                         // section line when show_plane_line is off).
        if show_end_lines && tick > 1e-9 {
            lines.push(nan);
            lines.push([ex, ey, 0.0]);
            lines.push(tip);
        }

        if show_arrows {
            // Arrowhead at the end of a short shaft along the viewing
            // direction, apex landing `arrow_ext` out from the tick tip. The
            // shared `append_arrow` takes the apex and the tip→base direction.
            let apex = [tip[0] + vx * arrow_ext, tip[1] + vy * arrow_ext, 0.0];
            let mut g = DimGeom::new();
            append_arrow(
                &mut g,
                glam::Vec3::new(apex[0] as f32, apex[1] as f32, 0.0),
                glam::Vec3::new(-vx as f32, -vy as f32, 0.0),
                &arrow_kind,
            );
            // Shaft from the tick tip to the arrowhead base.
            let a_len = match arrow_kind {
                ArrowKind::Triangle { size, size_mul, .. } => (size * size_mul) as f64,
                _ => arrow_size,
            };
            let base = [apex[0] - vx * a_len, apex[1] - vy * a_len, 0.0];
            lines.push(nan);
            lines.push(tip);
            lines.push(base);
            let mut it = g.dim_lines.chunks_exact(2);
            while let Some([p0, p1]) = it.next() {
                lines.push(nan);
                lines.push([p0[0] as f64, p0[1] as f64, 0.0]);
                lines.push([p1[0] as f64, p1[1] as f64, 0.0]);
            }
            coloured.extend(own_colour_arrow_wires(
                &g.arrow_parts,
                &h.value().to_string(),
                sel,
                lw_px,
                color[3],
                &|p| [p[0] as f64, p[1] as f64, 0.0],
            ));
            for t in g.arrow_fill.chunks_exact(3) {
                for p in t {
                    fill.push([p[0] as f64, p[1] as f64, 0.0]);
                }
            }
        }

        // Identifier glyph outboard of the tick tip, centred on the cut line.
        if !s.label.trim().is_empty() && label_h > 1e-6 {
            let approx_w = label_h * 0.7 * s.label.chars().count().max(1) as f64;
            // Gap past the tip along the outward direction — the style's
            // `identifier_offset` when decoded; for the far (negative-outward)
            // end drop a text height so the glyph clears the tick. Centre the
            // run on the cut line's X.
            let gap = style
                .map(|st| st.label_offset)
                .filter(|v| *v > 1e-9)
                .unwrap_or(label_h * 0.35);
            let drop = if osign < 0.0 { label_h } else { 0.0 };
            let base = [ex - approx_w * 0.5, tip[1] + oy * gap - drop];
            let (strokes, _) = crate::scene::text::lff::tessellate_text_ex(
                [0.0, 0.0],
                label_h as f32,
                0.0,
                1.0,
                0.0,
                "standard",
                &s.label,
            );
            let mut tp: Vec<[f64; 3]> = Vec::new();
            for stroke in &strokes {
                if stroke.len() < 2 {
                    continue;
                }
                if !tp.is_empty() {
                    tp.push(nan);
                }
                for &[gx, gy] in stroke {
                    tp.push([base[0] + gx as f64, base[1] + gy as f64, 0.0]);
                }
            }
            lines.push(nan);
            lines.extend(tp);
        }
    }

    let mut wires = Vec::new();
    // Lines (ticks + shafts + glyphs): a fill-free wire so the strokes render.
    let (lp, lp_low) = convert::tessellate::points_to_ds(lines);
    let mut lw = WireModel::solid(h.value().to_string(), lp, color, sel);
    lw.points_low = lp_low.into();
    lw.line_weight_px = lw_px;
    wires.push(lw);
    // Filled arrowheads: a separate wire carrying only triangles.
    if !fill.is_empty() {
        let (fp, fp_low) = convert::tessellate::points_to_ds(fill);
        let mut fw = WireModel::solid(h.value().to_string(), Vec::new(), color, sel);
        fw.fill_tris = fp;
        fw.fill_tris_low = fp_low;
        fw.line_weight_px = lw_px;
        wires.push(fw);
    }
    wires.extend(coloured);
    wires
}

/// The proxy entity's own resolved style — what ByBlock primitives draw in.
#[derive(Clone, Copy)]
pub(crate) struct ProxyInherit {
    pub color: [f32; 4],
    pub aci: u8,
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
}

/// The width a preview's text is drawn with, which its alignment is taken of:
/// the advance of a TrueType one's glyphs, the reach of any other's strokes.
fn text_width(document: &document::Document, t: &convert::proxy_graphics::ProxyText) -> f64 {
    let font = t.font_name(document);
    let factor = if t.width_factor > 0.0 { t.width_factor as f32 } else { 1.0 };
    let (height, oblique) = (t.height as f32, t.oblique as f32);
    let face = crate::text::font_face::Face::resolve(&font);
    if face.is_typeface() && !crate::text::web_font::requires_shaping(&t.text) {
        let bold = t.typeface.as_ref().is_some_and(|f| f.bold);
        return crate::text::glyph_quads::layout_glyph_quads_shared(height, 0.0, factor, oblique, 1.0, &font, bold, &t.text).1.into();
    }
    let (strokes, _) = crate::scene::text::lff::tessellate_text_ex([0.0, 0.0], height, 0.0, factor, oblique, &font, &t.text);
    let (lo, hi) = strokes.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    if lo <= hi { f64::from(hi - lo) } else { 0.0 }
}

/// Wires for a decoded proxy-graphics preview. Each primitive's traits
/// resolve against its sub-entity layer (ByLayer) or the proxy entity itself
/// (ByBlock); primitives sharing a style share one wire. `show` turns a colour
/// a primitive brings along into the one drawn (background, locked layer).
fn proxy_preview_wires(
    document: &document::Document,
    e: &EntityType,
    dec: &convert::proxy_graphics::Decoded,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Vec<WireModel> {
    use crate::scene::convert::proxy_graphics::{MarkerSize, ProxyColor, ProxyStyle, LT_BYBLOCK, LT_BYLAYER, MARKER};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    if dec.is_empty() {
        return Vec::new();
    }
    let name = e.common().handle.value().to_string();
    let nan = [f64::NAN; 3];
    let layer_name = |index: Option<u32>| -> &str {
        index
            .and_then(|i| document.layers.iter().nth(i as usize))
            .map_or(e.common().layer.as_str(), |layer| layer.name.as_str())
    };
    // (colour, aci, pattern length, pattern, lineweight px) of a style.
    let resolve = |style: &ProxyStyle| -> ([f32; 4], u8, f32, [f32; 8], f32) {
        let layer_name = layer_name(style.layer);
        let layer =
            view::render::layer_render_style_viewport(document, layer_name, active_viewport);
        let (color, aci) = match style.color {
            ProxyColor::ByBlock => (own.color, own.aci),
            ProxyColor::ByLayer => {
                let aci = match document.layers.get(layer_name).map(|l| &l.color) {
                    Some(document::types::Color::Index(i)) => *i,
                    _ => 0,
                };
                (show(layer.color), aci)
            }
            ProxyColor::Aci(a) => (
                show(convert::tess_util::aci_to_rgba(
                    &document::types::Color::Index(a),
                )),
                a,
            ),
            ProxyColor::Rgb(r, g, b) => {
                let [r, g, b] = convert::tess_util::authored_rgb([
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0,
                ]);
                (show([r, g, b, 1.0]), 0)
            }
        };
        let (pattern_length, pattern) = match style.linetype {
            LT_BYBLOCK => (own.pattern_length, own.pattern),
            LT_BYLAYER => (layer.pat_len, layer.pat),
            index => document
                .line_types
                .iter()
                .filter(|lt| {
                    !lt.name.eq_ignore_ascii_case("ByLayer")
                        && !lt.name.eq_ignore_ascii_case("ByBlock")
                })
                .nth(index as usize)
                .map_or((own.pattern_length, own.pattern), |lt| {
                    view::render::resolve_pattern(
                        &document.line_types,
                        &lt.name,
                        document.header.linetype_scale as f32,
                    )
                }),
        };
        let lw_px = match style.lineweight {
            w if w >= 0 => view::render::lineweight_to_px(&document::types::LineWeight::Value(w)),
            -1 if style.layer.is_some() => layer.lw_px,
            _ => own.line_weight_px,
        };
        (color, aci, pattern_length, pattern, lw_px)
    };
    let wire = |style: &ProxyStyle, lines: &[[f64; 3]], tris: Vec<[f64; 3]>| {
        let (color, aci, pattern_length, pattern, lw_px) = resolve(style);
        let (pts, pts_low) = convert::tessellate::points_to_ds(lines.iter().copied());
        let mut w = WireModel::solid(name.clone(), pts, color, sel);
        w.points_low = pts_low.into();
        let (tris, tris_low) = convert::tessellate::points_to_ds(tris);
        w.fill_tris = tris;
        w.fill_tris_low = tris_low;
        w.line_weight_px = lw_px;
        w.set_dash_pattern(pattern_length, pattern);
        w.aci = aci;
        w
    };

    // Runs in the order they were emitted, each joining the one before it
    // when it has the same style. The separators between runs are inserted
    // on the join below, so a style with a single run — a civil surface's
    // whole edge set arrives as one cache-shared buffer — joins without a
    // copy.
    let mut lines: Vec<(ProxyStyle, Vec<Arc<Vec<[f64; 3]>>>)> = Vec::new();
    let mut push_run = |style: ProxyStyle, run: Arc<Vec<[f64; 3]>>| match lines.last_mut() {
        Some((last, runs)) if *last == style => runs.push(run),
        _ => lines.push((style, vec![run])),
    };
    for poly in &dec.polylines {
        push_run(poly.style, Arc::clone(&poly.points));
    }
    // Text labels, after the lines: a TrueType one as glyph quads, like any
    // other text; the strokes of any other, and of one that needs shaping.
    let mut glyphs: BTreeMap<ProxyStyle, Vec<(&convert::proxy_graphics::ProxyText, String, f32)>> =
        BTreeMap::new();
    let mut text_fills: BTreeMap<ProxyStyle, Vec<[f64; 3]>> = BTreeMap::new();
    for t in &dec.texts {
        let font = t.font_name(document);
        let width = if t.width_factor > 0.0 {
            t.width_factor
        } else {
            1.0
        };
        let face = crate::text::font_face::Face::resolve(&font);
        if face.is_typeface() && !crate::text::web_font::requires_shaping(&t.text) {
            glyphs
                .entry(t.style)
                .or_default()
                .push((t, font, width as f32));
            continue;
        }
        // Lay out unrotated, shift by the alignment, then turn.
        let (strokes, text_tris) = crate::scene::text::lff::tessellate_text_ex(
            [0.0, 0.0],
            t.height as f32,
            0.0,
            width as f32,
            t.oblique as f32,
            &font,
            &t.text,
        );
        let (min_x, max_x) = strokes
            .iter()
            .flatten()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let shift_x = if min_x <= max_x {
            -(min_x as f64 + t.align[0] * (max_x - min_x) as f64)
        } else {
            0.0
        };
        let shift_y = -t.align[1] * t.height;
        let (sin, cos) = t.rotation.sin_cos();
        let place = |&[x, y]: &[f32; 2]| {
            let (x, y) = (x as f64 + shift_x, y as f64 + shift_y);
            [
                t.position[0] + x * cos - y * sin,
                t.position[1] + x * sin + y * cos,
                t.position[2],
            ]
        };
        for stroke in strokes.iter().filter(|s| s.len() >= 2) {
            push_run(t.style, Arc::new(stroke.iter().map(place).collect()));
        }
        if !text_tris.is_empty() {
            text_fills
                .entry(t.style)
                .or_default()
                .extend(text_tris.iter().map(place));
        }
    }
    let mut fills: BTreeMap<ProxyStyle, Vec<[f64; 3]>> = BTreeMap::new();
    for fill in &dec.fills {
        fills
            .entry(fill.style)
            .or_default()
            .extend_from_slice(&fill.tris);
    }
    // The fills under the lines, as transparent as the object is.
    let mut wires: Vec<WireModel> = fills
        .into_iter()
        .map(|(style, tris)| {
            let mut w = wire(&style, &[], tris);
            if matches!(style.color, ProxyColor::Aci(_) | ProxyColor::Rgb(..)) {
                w.color[3] = own.color[3];
            }
            w
        })
        .collect();
    wires.extend(lines
        .into_iter()
        .filter_map(|(style, runs)| match runs.as_slice() {
            // One run draws in place: no grouping copy of the shared buffer.
            [run] => (run.len() >= 2).then(|| wire(&style, run, Vec::new())),
            runs => {
                let cap = runs.iter().map(|run| run.len() + 1).sum::<usize>() - 1;
                let mut buf = Vec::with_capacity(cap);
                for run in runs {
                    if !buf.is_empty() {
                        buf.push(nan);
                    }
                    buf.extend_from_slice(run);
                }
                (buf.len() >= 2).then(|| wire(&style, &buf, Vec::new()))
            }
        }));
    wires.extend(text_fills.into_iter().map(|(style, tris)| wire(&style, &[], tris)));
    wires.extend(glyphs.into_iter().filter_map(|(style, labels)| {
        let mut w = wire(&style, &[], Vec::new());
        let (mut verts, mut searchable) = (Vec::new(), Vec::new());
        for (t, font, width) in labels {
            // The font asks for the italic face, and slants its letters itself
            // where the family lacks one.
            let bold = t.typeface.as_ref().is_some_and(|f| f.bold);
            let oblique = t.oblique as f32;
            let (quads, adv_width) = crate::text::glyph_quads::layout_glyph_quads_shared(
                t.height as f32,
                t.rotation as f32,
                width,
                oblique,
                1.0,
                &font,
                bold,
                &t.text,
            );
            let (x, y) = (-t.align[0] * adv_width as f64, -t.align[1] * t.height);
            let (sin, cos) = t.rotation.sin_cos();
            let origin = [
                t.position[0] + x * cos - y * sin,
                t.position[1] + x * sin + y * cos,
                t.position[2],
            ];
            crate::display::text_vertex::push_glyph_vertices(
                &mut verts, &quads, origin, 1.0, w.color, 0.0,
            );
            let text = crate::display::wire_model::clean_searchable_text(&t.text);
            if !text.is_empty() {
                searchable.push(crate::display::wire_model::SearchableTextRun {
                    text,
                    origin,
                    height: t.height as f32,
                    rotation: t.rotation as f32,
                    color: w.color,
                    bold,
                    font,
                    adv_width,
                    shear: oblique.tan(),
                    mirrored: false,
                });
            }
        }
        if verts.is_empty() {
            return None;
        }
        w.aabb = verts
            .iter()
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, v| {
                let [x, y, _] = v.pos;
                [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
            });
        w.text_verts = verts;
        w.searchable_text = searchable;
        Some(w)
    }));
    // Markers: a screen-sized one scales with the viewport about its point.
    for m in &dec.markers {
        let scale = match m.size {
            MarkerSize::Screen(_) => 1.0,
            MarkerSize::World(size) => size,
        };
        let buf: Vec<[f64; 3]> = MARKER.iter().map(|[x, y]| [m.at[0] + x * scale, m.at[1] + y * scale, m.at[2]]).collect();
        let mut w = wire(&m.style, &buf, Vec::new());
        if let MarkerSize::Screen(percent) = m.size {
            w.point_marker = Some(Box::new(crate::display::wire_model::PointMarker {
                origin: glam::DVec3::from_array(m.at),
                normal: glam::DVec3::Z,
                axis_x: glam::DVec3::X,
                axis_y: glam::DVec3::Y,
                viewport_percent: percent,
            }));
        }
        wires.push(w);
    }
    // Each wire a rank in the object's draw order slot, in that order, so a
    // later primitive lies over an earlier one where they cross (as the
    // underlay wires do).
    let count = wires.len();
    if count > 1 {
        for (index, w) in wires.iter_mut().enumerate() {
            w.set_depth_override(Some(-0.9 + 1.8 * index as f32 / (count - 1) as f32));
        }
    }
    wires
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
#[allow(clippy::too_many_arguments)]
fn tessellate_entity_inner(
    document: &document::Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    e: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    // World-space XY view AABB (post `world_offset` subtraction). When
    // `Some`, entities whose AABB doesn't intersect this rect are skipped.
    view_aabb: Option<[f32; 4]>,
    // World units per screen pixel for LOD culling. `None` = no LOD.
    world_per_pixel: Option<f32>,
    // `Some` only when tessellating content shown inside a paper-space viewport:
    // the factor on a complex linetype's pattern there, and whether it is
    // walked. PSLTSCALE reaches plain dashes through the viewport's GPU uniform,
    // but a complex linetype's dashes and glyphs are baked, so they take it here.
    viewport_lt: Option<&crate::scene::viewport_walk::ViewportLt>,
    // The scene's reference-only designation set (API v9): drives the
    // `WireModel::reference_only` stamp for dimensions' synthesis paths that
    // bypass the wrapper's post-stamp.
    reference_only: &HashSet<Handle>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    let contextual = crate::scene::annotative::entity_for_annotation_context(
        document,
        e,
        annotation_scale_handle,
    );
    let e = contextual.as_ref();
    let h = e.common().handle;
    let sel = selected.contains(&h);
    if matches!(e, EntityType::LwPolyline(_) | EntityType::Polyline2D(_)) {
        if let Some(wires) = block_cache.and_then(|cache| {
            cache.refedit_polyline(
                document,
                e,
                sel,
                bg_color,
                anno_scale,
                complex_linetype_anno(document, anno_scale, viewport_lt.map(|lt| lt.factor)),
                display_options,
            )
        }) {
            return wires;
        }
    }
    // A linetype follows the annotation scale whether or not its object is
    // annotative, so it reads the scale as it came in.
    let linetype_anno = anno_scale;
    // Per-object annotation contexts store each representation relative to the
    // native/default scale. Resolve that ratio once before TEXT/MTEXT,
    // DIMENSION, and MULTILEADER reach their independent tessellation paths.
    let anno_scale = if matches!(
        e,
        EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::Dimension(_)
            | EntityType::MultiLeader(_)
            | EntityType::Tolerance(_)
    ) {
        crate::scene::annotative::effective_annotation_scale_for(
            document,
            e,
            anno_scale,
            annotation_scale_handle,
        )
    } else {
        anno_scale
    };

    // Frustum + LOD cull for non-Insert, non-Viewport entities. Insert is
    // handled separately (its WCS bbox depends on the block defn AABB ×
    // Insert transform — done inside expand_insert). Viewports always emit
    // so the viewport frame stays visible regardless of zoom.
    let needs_cull = view_aabb.is_some() || world_per_pixel.is_some();
    if needs_cull {
        match e {
            EntityType::Viewport(_) | EntityType::Insert(_) => {}
            _ => {
                let ab = entity_aabb_in(document, e);
                if ab != WireModel::UNBOUNDED_AABB {
                    if let Some(view) = view_aabb {
                        if cache::block_cache::aabb_disjoint_xy(ab, view) {
                            return vec![];
                        }
                    }
                    if let Some(wpp) = world_per_pixel {
                        let w_px = (ab[2] - ab[0]).abs();
                        let h_px = (ab[3] - ab[1]).abs();
                        // Keep in sync with `cache::block_cache::MIN_PIXEL_SIZE`.
                        // Text entities render as SDF glyph quads (crisp at every
                        // zoom, no LOD), so they must reach the full path even at
                        // sub-5 px — never substitute the stub.
                        let is_text = matches!(
                            e,
                            EntityType::Text(_)
                                | EntityType::MText(_)
                                | EntityType::AttributeDefinition(_)
                                | EntityType::AttributeEntity(_)
                                | EntityType::Tolerance(_)
                        );
                        // Face3D is exempt from the sub-pixel stub: it is trivially
                        // cheap to tessellate (4 corners → 2 tris), so there is no
                        // cost to draw it full at any zoom, and the cube-stub
                        // otherwise pops/coarsens flat faces across the threshold.
                        let is_face3d = matches!(e, EntityType::Face3D(_));
                        let is_3d_entity = matches!(
                            e,
                            EntityType::Solid3D(_)
                                | EntityType::Mesh(_)
                                | EntityType::PolyfaceMesh(_)
                                | EntityType::PolygonMesh(_)
                                | EntityType::Body(_)
                                | EntityType::Region(_)
                                | EntityType::Surface(_)
                        );
                        if !is_text && !is_face3d && w_px.max(h_px) / wpp < 5.0 {
                            // Sub-pixel entity: emit a stub instead of
                            // nothing so it stays visible / selectable /
                            // hit-test'able at any zoom. 2-D entities
                            // get the cheap diagonal segment; 3-D
                            // entities get an AABB cube so their
                            // footprint doesn't drift when the camera
                            // crosses the LOD threshold. See #19.
                            let (entity_color, _, _, _, aci_idx) =
                                view::render::render_style_for_viewport(
                                    document,
                                    e,
                                    active_viewport,
                                );
                            let entity_color = view::render::adapt_to_bg(entity_color, bg_color);
                            let entity_color = fade_if_locked(document, e, entity_color, bg_color, display_options);
                            if is_3d_entity {
                                // `ab` is already in the local frame
                                // (entity_aabb subtracted world_offset
                                // XY). The bbox z fields are still in
                                // WCS, so subtract `world_offset[2]` to
                                // match — otherwise the stub sits at a
                                // different z than the full tessellation
                                // and the geometry visibly shifts when
                                // the camera crosses the LOD threshold.
                                let bbox = e.as_entity().bounding_box();
                                let oz = 0.0_f64;
                                let z_min = (bbox.min.z - oz) as f32;
                                let z_max = (bbox.max.z - oz) as f32;
                                return vec![lod_stub_wire_3d(
                                    h.value().to_string(),
                                    entity_color,
                                    sel,
                                    aci_idx,
                                    ab,
                                    z_min,
                                    z_max,
                                )];
                            }
                            return vec![lod_stub_wire(
                                h.value().to_string(),
                                entity_color,
                                sel,
                                aci_idx,
                                ab,
                                0.0,
                                0.0,
                            )];
                        }
                    }
                }
            }
        }
    }

    if let EntityType::Viewport(vp) = e {
        // The sheet viewport (overall/id=1) is never shown — it represents the
        // paper boundary, not a user-defined content window.
        if Scene::is_sheet_viewport(document, vp) {
            return vec![];
        }
        let is_active = active_viewport == Some(h);
        let (style_color, style_length, style_pattern, line_weight_px, aci) =
            view::render::render_style_for_viewport(document, e, active_viewport);
        let color = if sel {
            [1.0, 1.0, 1.0, 1.0]
        } else if is_active {
            [1.0, 0.90, 0.20, 1.0]
        } else {
            view::render::adapt_to_bg(style_color, bg_color)
        };
        // The marks of the active viewport are the editor's own; any other
        // border draws like the rest of the sheet, in the linetype, lineweight
        // and pen of its viewport.
        let (pattern_length, pattern, line_weight_px) = if is_active {
            (1.5_f32, [0.8, -0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0_f32], 1.5)
        } else {
            (style_length, style_pattern, line_weight_px)
        };
        let mut wires = convert::tessellate::tessellate(
            document,
            h,
            e,
            sel,
            color,
            pattern_length,
            pattern,
            line_weight_px,
            1.0,
            annotation_scale_handle,
            world_per_pixel,
            bg_color,
            false,
            display_options,
        );
        let ab = entity_aabb_in(document, e);
        for w in &mut wires {
            if !is_active {
                w.aci = aci;
            }
            set_wire_aabb(w, ab);
        }
        return wires;
    }

    let (entity_color, pattern_length, pattern, line_weight_px, aci) =
        view::render::render_style_for_viewport(document, e, active_viewport);
    let contrast_bg = convert::tessellate::text_contrast_background(e, bg_color);
    let entity_color = view::render::adapt_to_bg(entity_color, contrast_bg);
    let entity_color = fade_if_locked(document, e, entity_color, bg_color, display_options);
    let lt_scale = document.header.linetype_scale as f32 * e.common().linetype_scale as f32;
    let lt_name = view::render::linetype_name_for_viewport(document, e, active_viewport);
    // Paper-space linetype scaling belongs to the viewport uniform. Keeping
    // resident geometry at its model-space scale prevents every MSPACE wheel
    // tick from rebuilding and uploading the viewport's complete wire set.
    let pslt_factor = 1.0_f32;
    // A multi-view block reference draws the block of its view from above,
    // and the texts of a tag.
    if matches!(e, EntityType::Extended(_)) {
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .next()
        {
            let expanded = expand_block_object(
                document,
                &block_use.insert,
                h,
                sel,
                active_viewport,
                bg_color,
                anno_scale,
                annotation_scale_handle,
                block_cache,
                view_aabb,
                world_per_pixel,
                pslt_factor,
                BlockObjectOptions {
                    scale_policy: block_use.scale_policy,
                    complex_lt_anno: Some(complex_linetype_anno(
                        document,
                        linetype_anno,
                        viewport_lt.map(|lt| lt.factor),
                    )),
                    ..BlockObjectOptions::default()
                },
                display_options,
            );
            let style = expanded.style;
            let mut wires = expanded.wires;
            crate::scene::convert::insert_tess::append_insert_attribute_wires(
                &mut wires,
                document,
                &block_use.insert,
                h,
                sel,
                style.color,
                style.pattern_length,
                style.pattern,
                style.line_weight_px,
                style.layer,
                style.layer_plottable,
                bg_color,
                expanded.is_xref,
                pslt_factor,
                anno_scale,
                annotation_scale_handle,
                display_options,
            );
            return wires;
        }
    }

    // ── Proxy / application object: draw its cached preview ──────────────────
    if let Some(wires) = proxy_wires(
        document,
        e,
        ProxyInherit {
            color: entity_color,
            aci,
            pattern_length,
            pattern,
            line_weight_px,
        },
        active_viewport,
        sel,
        display_options.off_plan,
        &|color| {
            let color = view::render::adapt_to_bg(color, bg_color);
            fade_if_locked(document, e, color, bg_color, display_options)
        },
    ) {
        return wires;
    }

    // ── Section symbol (AcDbSectionSymbol): draw the "A-A" cut mark ──────────
    //
    // The DWG reader decodes the two cut-line endpoints, the signed end ticks
    // and the identifier. Synthesize the end ticks + arrowheads + label glyphs
    // so the mark is visible on the layout. The raw
    // record is still preserved for lossless write-back.
    if let EntityType::SectionSymbol(s) = e {
        return section_symbol_wires(
            document,
            s,
            document.section_view_style.as_ref(),
            h,
            entity_color,
            sel,
            line_weight_px,
        );
    }
    // Drawing-view borders are non-plotting aids: nothing is drawn normally,
    // but the view must still be click-selectable anywhere inside its
    // rectangle — emit an invisible pick-only wire carrying the border rect as
    // its interior pick surface. When selected, the rect outline is drawn so
    // the selection has visible feedback.
    if let EntityType::ViewBorder(b) = e {
        let (x0, y0) = (b.min[0], b.min[1]);
        let (x1, y1) = (b.max[0], b.max[1]);
        if !(x1 > x0 && y1 > y0) {
            return vec![];
        }
        let (pick_tris, pick_tris_low) =
            super::tessellate::points_to_ds(crate::entities::common::quad_pick_tris(&[
                [x0, y0, 0.0],
                [x1, y0, 0.0],
                [x1, y1, 0.0],
                [x0, y1, 0.0],
            ]));
        let points: Vec<[f32; 3]> = if sel {
            vec![
                [x0 as f32, y0 as f32, 0.0],
                [x1 as f32, y0 as f32, 0.0],
                [x1 as f32, y1 as f32, 0.0],
                [x0 as f32, y1 as f32, 0.0],
                [x0 as f32, y0 as f32, 0.0],
            ]
        } else {
            Vec::new()
        };
        return vec![WireModel {
            name: crate::display::wire_model::WireName::from_handle(h),
            color: WireModel::SELECTED,
            selected: sel,
            aabb: [x0 as f32, y0 as f32, x1 as f32, y1 as f32],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                key_vertices: vec![[x0, y0, 0.0], [x1, y1, 0.0]],
                extras: crate::scene::model::wire_model::WireExtras {
                    pick_tris,
                    pick_tris_low,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }];
    }

    // Render non-annotative dimensions from their stored picture block.
    // Rebuild geometry only when no usable block exists. An empty expansion
    // can mean every picture member is on an off layer, so it must not fall
    // through to synthesized geometry; a picture of nothing but definition
    // points is not usable.
    if matches!(e, EntityType::Dimension(_)) {
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .find(|block_use| block_use.active)
        {
            let mut wires = expand_block_object(
                document,
                &block_use.insert,
                h,
                sel,
                active_viewport,
                bg_color,
                anno_scale,
                annotation_scale_handle,
                block_cache,
                view_aabb,
                world_per_pixel,
                pslt_factor,
                BlockObjectOptions {
                    suppress_root_points: block_use.suppress_root_points,
                    scale_policy: block_use.scale_policy,
                    complex_lt_anno: Some(complex_linetype_anno(
                        document,
                        linetype_anno,
                        viewport_lt.map(|lt| lt.factor),
                    )),
                    ..BlockObjectOptions::default()
                },
                display_options,
            )
            .wires;
            let has_picture = !wires.is_empty()
                || document
                    .block_records
                    .get(&block_use.insert.block_name)
                    .is_some_and(|block| {
                        block.entity_handles.iter().any(|&member| {
                            document
                                .get_entity(member)
                                .is_some_and(|member| !matches!(member, EntityType::Point(_)))
                        })
                    });
            if has_picture {
                // The block's lines run to the arrow tips: cut them at the
                // bases, as the rebuilt geometry does.
                crate::scene::convert::dim_block_trim::trim_block_lines_at_arrow_bases(&mut wires);
                let aabb = entity_aabb_in(document, e);
                for wire in &mut wires {
                    if !wire.points.is_empty() || !wire.fill_tris.is_empty() {
                        set_wire_aabb(wire, aabb);
                    }
                }
                return wires;
            }
        }
    }

    if let EntityType::Dimension(dim) = e {
        let aabb = entity_aabb_in(document, e);
        use crate::scene::convert::dimension_tess::DimensionTess;
        let mut wires = dim.tessellate(
            document,
            h,
            sel,
            entity_color,
            line_weight_px,
            anno_scale,
            selected,
            active_viewport,
            bg_color,
            view_aabb,
            world_per_pixel,
            reference_only,
            display_options,
        );
        for w in &mut wires {
            set_wire_pen(document, e, w, aci, bg_color, display_options);
            // The whole-dimension box is a broad-phase hint for stroke/fill
            // wires (picked by proximity). An empty SDF-text wire instead
            // keeps its own tight glyph-box AABB so the text pick box hugs the
            // text — clicking empty space inside the dimension selects nothing,
            // only the lines or the text do.
            if !w.points.is_empty() || !w.fill_tris.is_empty() {
                set_wire_aabb(w, aabb);
            }
        }
        return wires;
    }

    if let EntityType::MultiLeader(ml) = e {
        let aabb = entity_aabb_in(document, e);
        use crate::scene::convert::multileader_tess::MultiLeaderTess;
        let mut wires = ml.tessellate(
            document,
            h,
            sel,
            entity_color,
            line_weight_px,
            anno_scale,
            active_viewport,
            annotation_scale_handle,
            block_cache,
            view_aabb,
            world_per_pixel,
            bg_color,
            complex_linetype_anno(document, linetype_anno, viewport_lt.map(|lt| lt.factor)),
            display_options,
        );
        for w in &mut wires {
            set_wire_pen(document, e, w, aci, bg_color, display_options);
            // As with dimensions: keep the whole-leader box only on stroke/fill
            // wires; empty SDF-text wires keep their tight glyph-box AABB.
            if !w.points.is_empty() || !w.fill_tris.is_empty() {
                set_wire_aabb(w, aabb);
            }
        }
        return wires;
    }

    // ── Table baked-block fast path ─────────────────────────────────────────
    //
    // A table may store final rendered geometry (cell text, gridlines,
    // fill) into a per-instance block (usually `*T###`) referenced through
    // `table.block_record_handle`. The block's text uses the *displayed*
    // height; synthesising cells from `self.rows + TableStyle` instead would
    // re-apply the table's scale factor on top of already-baked geometry.
    // When the block exists we render it directly. Same pattern as
    // Dimension's `block_name`.
    if let EntityType::Table(table) = e {
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .find(|block_use| {
                    block_use.active
                        && block_use.role == crate::scene::render_graph::BlockRole::TablePicture
                })
        {
            let mut wires = expand_block_object(
                document,
                &block_use.insert,
                h,
                sel,
                active_viewport,
                bg_color,
                anno_scale,
                annotation_scale_handle,
                block_cache,
                view_aabb,
                world_per_pixel,
                pslt_factor,
                BlockObjectOptions {
                    scale_policy: block_use.scale_policy,
                    complex_lt_anno: Some(complex_linetype_anno(
                        document,
                        linetype_anno,
                        viewport_lt.map(|lt| lt.factor),
                    )),
                    ..BlockObjectOptions::default()
                },
                display_options,
            )
            .wires;
            if !wires.is_empty() {
                super::table_picture_snaps::snap_to_borders(&mut wires, table);
                let aabb = entity_aabb_in(document, e);
                for wire in &mut wires {
                    if !wire.points.is_empty() || !wire.fill_tris.is_empty() {
                        set_wire_aabb(wire, aabb);
                    }
                }
                return wires;
            }
        }

        let table_anno = 1.0;
        let mut wires = crate::entities::table::tessellate_table(
            table,
            document,
            sel,
            entity_color,
            line_weight_px,
            table_anno,
            display_options.field_display,
        );
        for block_use in
            crate::scene::render_graph::entity_render_block_uses(document, e, table_anno)
                .into_iter()
                .filter(|block_use| {
                    block_use.role == crate::scene::render_graph::BlockRole::TableCell
                })
        {
            wires.extend(
                expand_block_object(
                    document,
                    &block_use.insert,
                    h,
                    sel,
                    active_viewport,
                    bg_color,
                    table_anno,
                    None,
                    block_cache,
                    view_aabb,
                    world_per_pixel,
                    pslt_factor,
                    BlockObjectOptions {
                        scale_policy: block_use.scale_policy,
                        complex_lt_anno: Some(complex_linetype_anno(
                            document,
                            linetype_anno,
                            viewport_lt.map(|lt| lt.factor),
                        )),
                        ..BlockObjectOptions::default()
                    },
                    display_options,
                )
                .wires,
            );
        }
        if !wires.is_empty() {
            let aabb = entity_aabb_in(document, e);
            for wire in &mut wires {
                wire.aci = aci;
                if !wire.points.is_empty() || !wire.fill_tris.is_empty() {
                    set_wire_aabb(wire, aabb);
                }
            }
            return wires;
        }
    }

    if let EntityType::Insert(ins) = e {
        // `insert_point` is in the OCS of `normal`.
        let w = document::types::Matrix3::arbitrary_axis(ins.normal) * ins.insert_point;
        let ip = glam::DVec3::new(w.x, w.y, w.z);
        let marker = WireModel {
            name: crate::display::wire_model::WireName::from_handle(h),
            color: entity_color,
            selected: sel,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: crate::scene::model::wire_model::WireExtras {
                    snap_pts: vec![(ip, model::wire_model::SnapHint::Insertion)],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };

        let expanded = expand_block_object(
            document,
            ins,
            h,
            sel,
            active_viewport,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            block_cache,
            view_aabb,
            world_per_pixel,
            pslt_factor,
            BlockObjectOptions {
                apply_xclip: true,
                complex_lt_anno: Some(complex_linetype_anno(
                    document,
                    linetype_anno,
                    viewport_lt.map(|lt| lt.factor),
                )),
                ..BlockObjectOptions::default()
            },
            display_options,
        );
        let style = expanded.style;
        let is_xref = expanded.is_xref;
        let mut wires = expanded.wires;

        if block_cache.is_some_and(|cache| cache.nested_attributes(h, ins)) {
            // These have already been drawn in the parent's original frame.
            wires.push(marker);
            return wires;
        }
        crate::scene::convert::insert_tess::append_insert_attribute_wires(
            &mut wires,
            document,
            ins,
            h,
            sel,
            style.color,
            style.pattern_length,
            style.pattern,
            style.line_weight_px,
            style.layer,
            style.layer_plottable,
            bg_color,
            is_xref,
            pslt_factor,
            anno_scale,
            annotation_scale_handle,
            display_options,
        );
        wires.push(marker);
        return wires;
    }

    let aabb = entity_aabb_in(document, e);

    // TEXT / MTEXT / ATTDEF / ATTRIB / Tolerance all render as SDF glyph quads
    // (crisp at every zoom), so there is no text LOD ladder — they fall through
    // to the full tessellation path below.

    let mut bases = convert::tessellate::tessellate(
        document,
        h,
        e,
        sel,
        entity_color,
        pattern_length,
        pattern,
        line_weight_px,
        anno_scale,
        annotation_scale_handle,
        world_per_pixel,
        bg_color,
        false,
        display_options,
    );
    let frame_mode =
        crate::scene::frame::entity_kind(e)
            .map(|kind| crate::scene::frame::mode(document, kind, display_options.image_frame));
    for b in &mut bases {
        set_wire_pen(document, e, b, aci, bg_color, display_options);
        // SDF text wires carry a glyph-bounds AABB (the true text extent) set
        // in the Text arm; entity_aabb would mis-place the pick box for MTEXT,
        // so don't clobber it. Every other wire takes the entity AABB.
        // The strokes of a hatch pattern keep the box of their own piece.
        if b.text_verts.is_empty() {
            let own = matches!(e, EntityType::Hatch(_));
            set_wire_aabb(b, if own { WireModel::UNBOUNDED_AABB } else { aabb });
        }
        if let Some(mode) = frame_mode {
            b.display_visible = mode != 0;
            b.plot_visible = mode == 1;
        }
        // OLEFRAME 2 shows an OLE object's frame without plotting it.
        if matches!(e, EntityType::Ole2Frame(_)) {
            b.plot_visible = crate::entities::ole2frame::frame_mode(document) == 1;
        }
        if matches!(e, EntityType::Wipeout(_)) {
            b.set_depth_override(Some(0.5));
            // Two pixels on the screen; a plot draws the frame in the pen of
            // the wipeout, like the frame of one inside a block.
            let pen = b.line_weight_px;
            b.set_fixed_screen_width(2.0);
            b.line_weight_px = pen;
        }
    }
    // An MLINE element draws in this viewport as the line it explodes to, on
    // the background and locked layer the entity's own colour adapts to.
    if let (EntityType::MLine(mline), false) = (e, sel) {
        for b in &mut bases {
            let (Some(color), Some(linetype)) = (b.element_color, b.element_linetype.as_deref())
            else {
                continue;
            };
            let (color, pattern_length, pattern, element_aci) =
                crate::scene::mline_style::element_style(
                    document,
                    mline,
                    color,
                    linetype,
                    active_viewport,
                );
            b.color = fade_if_locked(
                document,
                e,
                view::render::adapt_to_bg(color, bg_color),
                bg_color,
                display_options,
            );
            b.set_dash_pattern(pattern_length, pattern);
            b.aci = element_aci;
        }
    }
    // PDF underlay geometry: hidden, unplotted wires that object snaps
    // (nearest, intersection, perpendicular, centre) find, beside the page
    // frame — one per segment or circle, so they intersect each other.
    if let EntityType::Underlay(underlay) = e {
        for piece in crate::scene::model::pdf_vector::underlay_snap_geometry(underlay, document) {
            let (points, points_low) = convert::tessellate::points_to_ds(piece.points);
            let mut wire = WireModel::solid(h.value().to_string(), points, entity_color, sel);
            wire.points_low = points_low.into();
            wire.display_visible = false;
            wire.plot_visible = false;
            // Snaps find it; a click on the page does not select the underlay.
            wire.snap_only = true;
            if let Some((center, radius)) = piece.circle {
                wire.set_tangent_geoms(vec![
                    crate::scene::model::wire_model::TangentGeom::PlanarCircle {
                        center,
                        axis_x: [1.0, 0.0, 0.0],
                        axis_y: [0.0, 1.0, 0.0],
                        radius,
                    },
                ]);
                wire.set_snap_pts(vec![(
                    glam::DVec3::from(center),
                    crate::scene::model::wire_model::SnapHint::Center,
                )]);
            }
            // Each piece gets its own box (not the page's), so candidate
            // gathering only visits the pieces near the cursor.
            set_wire_aabb(&mut wire, WireModel::UNBOUNDED_AABB);
            bases.push(wire);
        }
        // DWF / DGN content: vector wires, sharp at every zoom.
        if let Some(def) = crate::entities::underlay::definition(underlay, document) {
            bases.extend(crate::scene::model::underlay_vector::display_wires(
                underlay,
                def,
                &h.value().to_string(),
                bg_color,
            ));
        }
    }

    // An MLINE's linetypes are its elements': its own plays no part.
    if let EntityType::MLine(mline) = e {
        if bases.iter().any(|wire| wire.element_linetype.is_some()) && !sel {
            let scale = (lt_scale
                * pslt_factor
                * complex_linetype_anno(document, linetype_anno, viewport_lt.map(|lt| lt.factor)))
            .max(1e-4);
            let mut walked = Vec::with_capacity(bases.len());
            for wire in bases {
                walked.extend(walk_mline_element(
                    document,
                    &mline.common.layer,
                    wire,
                    scale,
                    active_viewport,
                ));
            }
            bases = walked;
            for wire in &mut bases {
                set_wire_aabb(wire, aabb);
            }
        }
    }

    // A hidden mask frame remains selectable and appears while selected, but
    // contributes no visible line work during normal display. The interior
    // pick triangles remain intact.
    // Complex linetypes (with embedded shapes / text) expand the entity's
    // path along its tangent. A polyline with arc segments tessellates to one
    // wire per arc plus one wire of its straight segments, so it walks its own
    // ordered path (`polyline_lt_path`); every other entity is one wire.
    // A hatch has only hidden strokes for the snaps, and no path to walk.
    let own_complex = (!matches!(e, EntityType::MLine(_) | EntityType::Hatch(_)))
        .then(|| crate::catalog::linetypes::resolve_complex_lt(document, lt_name))
        .flatten();
    if let Some(clt) = own_complex {
        let complex_lt_anno =
            complex_linetype_anno(document, linetype_anno, viewport_lt.map(|lt| lt.factor));
        if let Some(base) = bases.first() {
            // `base.points` is the double-single HIGH half; at UTM coordinates
            // (−1.2M) that alone quantises to ~0.1, which jitters the complex
            // linetype's shapes and dashes. Reconstruct the absolute f64 path
            // (high + low).
            let (path, closure, band) = polyline_lt_path(document, e).unwrap_or_else(|| {
                let path = base
                    .points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if p[0].is_nan() {
                            return [f64::NAN; 3];
                        }
                        let l = base.points_low.get(i).unwrap_or([0.0; 3]);
                        [
                            p[0] as f64 + l[0] as f64,
                            p[1] as f64 + l[1] as f64,
                            p[2] as f64 + l[2] as f64,
                        ]
                    })
                    .collect();
                // A walk has no way round an endless line: it goes along it.
                let closure = match e {
                    EntityType::Ray(_) | EntityType::XLine(_) => DashClosure::Open,
                    _ => base.dash_closure,
                };
                (path, closure, None)
            });
            let scale = (lt_scale * pslt_factor * complex_lt_anno).max(1e-4);
            // A pattern under the view's pixel is not walked: the base wires
            // draw the path, which looks the same there.
            let period = complex_lt_period(&clt, scale);
            let seen = viewport_lt.is_none_or(|lt| period >= lt.min_period);
            // Nothing to walk (pattern blow-up guard): draw the base wires.
            let walked = seen
                .then(|| {
                    walk_complex_linetype(
                        &base.name,
                        &path,
                        &clt,
                        scale,
                        closure,
                        entity_color,
                        sel,
                        base.line_weight_px,
                        band.as_deref(),
                    )
                })
                .flatten();
            if let Some(mut wires) = walked {
                for wire in &mut wires {
                    // Each hairline batch has its own extent. The box index
                    // groups these under the entity for whole-object selection.
                    let box_hint = if !wire.points.is_empty()
                        && wire.world_width == 0.0
                        && wire.taper_widths.is_empty()
                        && wire.text_verts.is_empty()
                    {
                        WireModel::UNBOUNDED_AABB
                    } else {
                        aabb
                    };
                    set_wire_aabb(wire, box_hint);
                }
                // Dashes and gaps don't change where a wide band picks.
                if let (Some(first), Some(picks)) = (
                    wires.first_mut(),
                    bases.iter().find(|wire| !wire.pick_tris.is_empty()),
                ) {
                    first.pick_tris = picks.pick_tris.clone();
                    first.pick_tris_low = picks.pick_tris_low.clone();
                    let box_hint = first.aabb;
                    set_wire_aabb(first, box_hint);
                }
                // The dashes are drawn and picked. The entity's own path stays
                // beside them as hidden reference geometry, as for a block's
                // members, so that snaps find its corners, centres and what
                // lies in a gap (#5806).
                for mut path in bases {
                    path.display_visible = false;
                    path.plot_visible = false;
                    path.snap_only = true;
                    set_wire_aabb(&mut path, aabb);
                    wires.push(path);
                }
                return wires;
            }
        }
    }

    // DGN line-style: the linetype's real pattern lives in DGN line-style objects
    // (empty standard LTYPE), so `resolve_complex_lt` sees nothing. Render its
    // symbol blocks (e.g. a pipe's end circles) at the polyline endpoints and
    // apply the typed DGN stroke pattern to its parallel walls.
    let dgn_syms = convert::dgn_linestyle::symbol_blocks(document, lt_name);
    if !dgn_syms.is_empty() {
        let verts = convert::dgn_linestyle::polyline_points(e);
        if verts.len() >= 2 {
            let display_scale = lt_scale.max(1.0e-4) as f64;
            // The pipe body is drawn as two parallel walls, not a single centre
            // line: offset the host polyline by ±(symbol radius) so each wall
            // sits tangent to the end circles, and replace the centre line with
            // them. The radius is the rendered symbol extent after applying the
            // entity/global linetype display scale.
            let radius = dgn_syms
                .iter()
                .map(|s| {
                    convert::dgn_linestyle::symbol_radius(
                        document,
                        s.block,
                        s.scale / display_scale,
                    )
                })
                .fold(0.0_f64, f64::max);
            if radius > 1e-6 {
                // Preserve the typed stroke's signed dash/gap sequence and scale
                // every element by the linetype display scale. Combined with the
                // `dash_from_start` flag below, each wall tiles from its own start
                // vertex with no A-type end alignment.
                let native = convert::dgn_linestyle::wall_dashes(document, lt_name);
                let (wall_pat, wall_pat_len) = if !native.is_empty() {
                    let mut pat = [0.0_f32; 8];
                    let mut length = 0.0_f32;
                    for (slot, value) in pat.iter_mut().zip(native.iter().take(8)) {
                        let scaled = (*value * display_scale) as f32;
                        if scaled.is_finite() && scaled.abs() > 1.0e-6 {
                            *slot = scaled;
                            length += scaled.abs();
                        }
                    }
                    (pat, length)
                } else {
                    ([0.0_f32; 8], 0.0)
                };
                let mut rails = Vec::new();
                for sgn in [1.0_f64, -1.0] {
                    if let Some(off) = convert::dgn_linestyle::offset_host_entity(e, sgn * radius) {
                        let mut w = convert::tessellate::tessellate(
                            document,
                            h,
                            &off,
                            sel,
                            entity_color,
                            pattern_length,
                            pattern,
                            line_weight_px,
                            anno_scale,
                            annotation_scale_handle,
                            world_per_pixel,
                            bg_color,
                            false,
                            display_options,
                        );
                        for x in &mut w {
                            x.aci = aci;
                            set_wire_aabb(x, aabb);
                            if wall_pat_len > 1e-6 {
                                x.set_dash_pattern(wall_pat_len, wall_pat);
                                // DGN: draw the dash from this wall's own start
                                // vertex, no A-type end forcing. Each wall is a
                                // separate wire, so the two tile independently.
                                x.dash_from_start = true;
                            }
                        }
                        rails.append(&mut w);
                    }
                }
                if !rails.is_empty() {
                    bases = rails;
                }
            }
            let last = *verts.last().unwrap();
            for (i, sym) in dgn_syms.iter().enumerate() {
                let at = if i == 0 { verts[0] } else { last };
                let mut wires = convert::dgn_linestyle::place_block_wires(
                    document,
                    sym.block,
                    sym.scale / display_scale,
                    at,
                    entity_color,
                    line_weight_px,
                    anno_scale,
                    world_per_pixel,
                    bg_color,
                    display_options,
                );
                // The symbol wires come back named after the anonymous block's
                // internal entity handle. Re-key them to the host entity (like the
                // walls above) so the whole DET pipe picks/selects as one entity
                // instead of the symbols acting as separate phantom entities.
                let host_name = crate::display::wire_model::WireName::from_handle(h);
                for w in &mut wires {
                    w.name = host_name.clone();
                    w.aci = aci;
                    set_wire_aabb(w, aabb);
                    // A wipeout's frame sits ABOVE its own mask: the mask
                    // draws at the entity's rank, the frame half a rank
                    // closer, so the later mask pass fails the depth test at
                    // the frame's pixels instead of erasing it.
                    if matches!(e, EntityType::Wipeout(_)) {
                        w.set_depth_override(Some(0.5));
                    }
                }
                bases.extend(wires);
            }
        }
    }

    bases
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
        let mut el = document::entities::Ellipse::default();
        el.center = document::types::Vector3::new(0.0, 0.0, 0.0);
        el.major_axis = document::types::Vector3::new(10.0, 0.0, 0.0);
        el.normal = document::types::Vector3::new(0.0, 0.0, 1.0);
        el.minor_axis_ratio = 0.3;
        el.start_parameter = start;
        el.end_parameter = end;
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

/// Whether a Civil 3D display cache holds what the object draws rather than
/// a placeholder: a drawn cache opens with its layer, a placeholder with the
/// class name as text (record 36).
/// The proxy-graphics preview an entity carries: an unsupported entity's
/// cached vector preview, or that of an application object the codec names
/// but does not draw.
fn proxy_blob(e: &EntityType) -> Option<std::borrow::Cow<'_, [u8]>> {
    match e {
        EntityType::Unknown(_) => e
            .common()
            .graphic_data
            .as_deref()
            .map(std::borrow::Cow::Borrowed),
        EntityType::Extended(entity) => match &entity.data {
            document::entities::ExtendedEntityData::Proxy(proxy) => {
                Some(std::borrow::Cow::Owned(proxy.graphics.data()))
            }
            // Toolset objects the codec names but does not draw (walls,
            // doors, windows…) still carry the preview their application
            // cached.
            data if data.toolset_record().is_some() => e
                .common()
                .graphic_data
                .as_deref()
                .map(std::borrow::Cow::Borrowed),
            _ => None,
        },
        _ => None,
    }
}

/// The wires of a proxy or application object, at the top level or as a block
/// member. `None` when `e` has no preview that draws anything, so the caller
/// goes on to its other paths.
///
/// An unsupported application-specific entity arrives as `Unknown`. Its data is
/// a private format we cannot decode — but it usually ships a proxy-graphics
/// blob, the vector preview its author cached for exactly this case. Draw it
/// when the object enabler is missing, so the entity
/// occupies its real place instead of silently disappearing.
///
/// The display cache Civil 3D saved, when it kept one, is what a Civil 3D
/// object draws, styles applied. Otherwise the cache is a placeholder (the
/// class name and a box) and the object is rebuilt from its record, styled by
/// its Civil 3D style; a class not decoded draws nothing (`Some` and empty).
pub(crate) fn proxy_wires(
    document: &document::Document,
    e: &EntityType,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    off_plan: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Option<Vec<WireModel>> {
    if off_plan {
        if let Some(wires) = model_wires(document, e, own, active_viewport, sel, show) {
            return Some(wires);
        }
    }
    if let Some(dec) = crate::entities::arch::decoded(e, document) {
        return Some(proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show));
    }
    let blob = proxy_blob(e);
    if let EntityType::Extended(entity) = e {
        if let document::entities::ExtendedEntityData::Civil(data) = &entity.data {
            if data.civil_kind().is_some()
                && (!blob.as_deref().is_some_and(civil_drawn_cache) || crate::entities::civil::drawn_over_picture(data) || crate::entities::corridor::shown(document, data).is_some())
            {
                return Some(
                    crate::entities::civil::decoded(data, e.common().handle.value(), document)
                        .map_or_else(Vec::new, |dec| {
                            proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show)
                        }),
                );
            }
        }
    }
    let dec = convert::proxy_graphics::decode(blob?.as_ref());
    let wires = proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show);
    (!wires.is_empty()).then_some(wires)
}

/// The wires of an object that shows its model in a view that does not look
/// straight down; its body comes with the meshes. `None` for one that looks
/// the same in every view.
fn model_wires(
    document: &document::Document,
    e: &EntityType,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Option<Vec<WireModel>> {
    use crate::entities::{arch, civil};
    use crate::scene::model::wire_model::SnapHint;
    // The corners and the middles of the edges of a body, to snap to.
    let snaps = |edges: &[[glam::DVec3; 2]], color: [f32; 4]| {
        let mut wire = WireModel::solid(e.common().handle.value().to_string(), Vec::new(), color, sel);
        let mut seen = rustc_hash::FxHashSet::default();
        for [a, b] in edges {
            for (p, hint) in [(*a, SnapHint::Vertex), (*b, SnapHint::Vertex), ((*a + *b) / 2.0, SnapHint::EdgeMidpoint)] {
                if seen.insert(p.to_array().map(f64::to_bits)) {
                    wire.snap_pts.push((p, hint));
                }
            }
        }
        wire
    };
    if let Some(edges) = arch::body_edges(e, document) {
        return Some(vec![snaps(&edges, own.color)]);
    }
    let EntityType::Extended(entity) = e else { return None };
    let document::entities::ExtendedEntityData::Civil(data) = &entity.data else { return None };
    let handle = e.common().handle.value();
    let dec = civil::model(data, handle, document)?;
    // An object known by its saved picture alone keeps it.
    if proxy_blob(e).as_deref().is_some_and(civil_drawn_cache)
        && civil::decoded(data, handle, document).is_none_or(|plan| plan.is_empty())
    {
        return None;
    }
    let color = own.color;
    let mut wires = proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show);
    if wires.is_empty() {
        let mut wire = snaps(&[], color);
        wire.snap_pts = civil::part_points(data, handle, document).into_iter().map(|p| (p, SnapHint::Vertex)).collect();
        wires.push(wire);
    }
    Some(wires)
}

/// What a proxy, application or civil object draws, decoded into
/// primitives: the civil object rebuilt from its record when its cache is
/// only a placeholder, otherwise its proxy-graphics preview. `None` when it
/// draws nothing this way.
pub fn proxy_preview(
    document: &document::Document,
    e: &EntityType,
) -> Option<convert::proxy_graphics::Decoded> {
    if let Some(dec) = crate::entities::arch::decoded(e, document) {
        return Some(dec);
    }
    let blob = proxy_blob(e);
    if let EntityType::Extended(entity) = e {
        if let document::entities::ExtendedEntityData::Civil(data) = &entity.data {
            if data.civil_kind().is_some()
                && (!blob.as_deref().is_some_and(civil_drawn_cache) || crate::entities::civil::drawn_over_picture(data) || crate::entities::corridor::shown(document, data).is_some())
            {
                return crate::entities::civil::decoded(data, e.common().handle.value(), document)
                    .filter(|dec| !dec.is_empty());
            }
        }
    }
    blob.map(|blob| convert::proxy_graphics::decode(&blob))
        .filter(|dec| !dec.is_empty())
}

/// Draws the picture other programs show of the civil object `handle` again,
/// after an edit of what it is drawn from. An object without such a picture
/// is left without one, and one this program draws nothing of keeps its own.
pub fn redraw_saved_picture(document: &mut document::Document, handle: Handle) {
    let blob = |document: &document::Document| {
        let e = document.get_entity(handle)?;
        let EntityType::Extended(entity) = e else { return None };
        let document::entities::ExtendedEntityData::Civil(data) = &entity.data else { return None };
        proxy_blob(e).filter(|b| civil_drawn_cache(b.as_ref()))?;
        let mut drawn = crate::entities::civil::decoded(data, handle.value(), document).filter(|d| !d.is_empty())?;
        for t in drawn.texts.iter_mut().filter(|t| t.align != [0.0; 2]) {
            let width = text_width(document, t);
            let (x, y) = (-t.align[0] * width, -t.align[1] * t.height);
            let (sin, cos) = t.rotation.sin_cos();
            t.position[0] += x * cos - y * sin;
            t.position[1] += x * sin + y * cos;
            t.align = [0.0; 2];
        }
        convert::proxy_graphics::encode(&drawn)
    };
    if let Some(blob) = blob(document) {
        if let Some(e) = document.get_entity_mut(handle) {
            e.common_mut().graphic_data = Some(blob);
        }
    }
}

#[cfg(test)]
mod civil_proxy_tests {
    use super::*;
    use document::classes::ToolsetEntity;
    use document::entities::{EntityCommon, ExtendedEntity, ExtendedEntityData, ProxyGraphicRecord, ProxyGraphics};

    fn boxed(dxf_name: &str, placeholder: bool, document: &mut document::Document) -> EntityType {
        let mut data = Vec::new();
        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 0.4], [0.0, 0.4], [0.0, 0.0]];
        data.extend_from_slice(&(corners.len() as u32).to_le_bytes());
        for [x, y] in corners {
            for v in [x, y, 0.0f64] {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        let polyline = ProxyGraphicRecord::Unknown { record_type: 6, data };
        // A placeholder opens with the class name; a drawn cache with its
        // layer (record 16).
        let records = if placeholder {
            let name = document::entities::ProxyUnicodeText {
                position: document::types::Vector3::new(0.0, 0.0, 0.0),
                normal: document::types::Vector3::new(0.0, 0.0, 1.0),
                direction: document::types::Vector3::new(1.0, 0.0, 0.0),
                height: 0.2,
                width_factor: 1.0,
                oblique_angle: 0.0,
                text: dxf_name.into(),
            };
            vec![ProxyGraphicRecord::UnicodeText(name), polyline, ProxyGraphicRecord::FillOff]
        } else {
            vec![ProxyGraphicRecord::Unknown { record_type: 16, data: 0u32.to_le_bytes().to_vec() }, polyline]
        };
        arch_object(dxf_name, records, document)
    }

    /// An application object of class `dxf_name` whose saved display is
    /// `records`.
    fn arch_object(
        dxf_name: &str,
        records: Vec<ProxyGraphicRecord>,
        document: &mut document::Document,
    ) -> EntityType {
        let mut common = EntityCommon::default();
        common.handle = document.allocate_handle();
        common.layer = "0".into();
        assert!(common.set_proxy_graphics(&ProxyGraphics { records }));
        EntityType::Extended(Box::new(ExtendedEntity {
            common,
            data: ExtendedEntityData::Civil(ToolsetEntity {
                dxf_name: dxf_name.into(),
                cpp_class_name: String::new(),
                profiles: Vec::new(),
                dwg_type_code: 0,
                dwg_handle_bits: 0,
                dwg_source_version: None,
                raw_dwg_data: None,
                raw_dxf_codes: None,
                fields: Vec::new(),
                preview: Vec::new(),
            }),
        }))
    }

    fn wires(document: &document::Document, entity: &EntityType) -> Vec<WireModel> {
        tessellate_entity(
            document,
            &HashSet::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            entity,
            None,
            None,
            None,
            None,
            &HashSet::default(),
            Default::default(),
        )
    }

    /// A saved display of traits alone (layer, colour, linetype) and no
    /// geometry, as Civil 3D keeps for an object that shows nothing.
    fn traits_only() -> Vec<ProxyGraphicRecord> {
        [(16u32, 0u32), (14, 7), (18, 0)]
            .into_iter()
            .map(|(record_type, value)| ProxyGraphicRecord::Unknown {
                record_type,
                data: value.to_le_bytes().to_vec(),
            })
            .collect()
    }

    /// An object whose saved display draws nothing draws nothing: no
    /// stand-in line at the origin.
    #[test]
    fn an_object_whose_saved_display_draws_nothing_draws_nothing() {
        let mut document = document::Document::new();
        for class in ["AECC_TIN_SURFACE", "AECC_SURFACE_CONTOUR_LABEL_GROUP", "AEC_WALL"] {
            let object = arch_object(class, traits_only(), &mut document);
            let drawn: Vec<_> = wires(&document, &object)
                .into_iter()
                .filter(|wire| !wire.points.is_empty())
                .map(|wire| wire.points.to_vec())
                .collect();
            assert!(drawn.is_empty(), "{class} drew {drawn:?}");
        }
    }

    /// ZOOM Extents frames the drawing, not the origin such an object marked.
    #[test]
    fn zoom_extents_leaves_out_an_object_that_draws_nothing() {
        let mut scene = crate::scene::Scene::new();
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(350_000.0, 6_297_000.0, 0.0),
            document::types::Vector3::new(350_100.0, 6_297_050.0, 0.0),
        );
        scene.add_entity(EntityType::Line(line));
        let object = arch_object("AECC_TIN_SURFACE", traits_only(), &mut scene.session.document);
        scene.add_entity(object);

        let (min, _) = scene.model_space_extents().expect("the model has extents");
        assert!(
            min.x > 349_000.0 && min.y > 6_296_000.0,
            "the extents reach {min:?}, the line starts at (350000, 6297000)"
        );
    }

    /// A Civil 3D object draws the display cache Civil 3D saved, decoded
    /// class or not, but never a placeholder cache (class name and box at
    /// the origin).
    #[test]
    fn civil_drawn_cache_is_drawn_and_placeholder_is_not() {
        let mut document = document::Document::new();
        for class in ["AECC_PARCEL", "AECC_ALIGNMENT"] {
            let placeholder = boxed(class, true, &mut document);
            let drawn = boxed(class, false, &mut document);
            assert!(wires(&document, &placeholder).is_empty(), "{class}");
            assert!(wires(&document, &drawn).iter().any(|w| !w.points.is_empty()), "{class}");
        }
        let wall = boxed("AEC_WALL", true, &mut document);
        assert!(wires(&document, &wall).iter().any(|w| !w.points.is_empty()));
    }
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

#[cfg(test)]
mod proxy_wire_grouping_tests {
    use super::*;
    use crate::scene::convert::tessellate::points_to_ds;
    use std::sync::Arc;

    fn entity() -> EntityType {
        let mut common = document::entities::EntityCommon::default();
        common.handle = document::types::Handle::new(1);
        EntityType::Extended(Box::new(document::entities::ExtendedEntity {
            common,
            data: document::entities::ExtendedEntityData::Civil(document::classes::ToolsetEntity {
                dxf_name: "TEST".into(),
                cpp_class_name: String::new(),
                profiles: Vec::new(),
                dwg_type_code: 0,
                dwg_handle_bits: 0,
                dwg_source_version: None,
                raw_dwg_data: None,
                raw_dxf_codes: None,
                fields: Vec::new(),
                preview: Vec::new(),
            }),
        }))
    }

    fn wires_for(document: &document::Document, dec: &convert::proxy_graphics::Decoded) -> Vec<WireModel> {
        proxy_preview_wires(
            document,
            &entity(),
            dec,
            ProxyInherit {
                color: [0.0, 0.0, 0.0, 1.0],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
            },
            None,
            false,
            &|color| view::render::adapt_to_bg(color, [0.0, 0.0, 0.0, 1.0]),
        )
    }

    fn run(points: &[(f64, f64)]) -> convert::proxy_graphics::ProxyPolyline {
        convert::proxy_graphics::ProxyPolyline {
            points: Arc::new(points.iter().map(|&(x, y)| [x, y, 0.0]).collect()),
            style: convert::proxy_graphics::ProxyStyle::default(),
        }
    }

    /// A style with a single polyline draws that shared buffer in place —
    /// the same points the old grouping copy produced.
    #[test]
    fn single_run_draws_in_place() {
        let mut document = document::Document::new();
        let mut dec = convert::proxy_graphics::Decoded::default();
        dec.polylines.push(run(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]));
        dec.polylines.push(run(&[(2.0, 2.0), (3.0, 2.0)]));
        dec.polylines[1].style.color = convert::proxy_graphics::ProxyColor::Aci(1);
        let wires = wires_for(&document, &dec);
        assert_eq!(wires.len(), 2);
        let (want, _) = points_to_ds(dec.polylines[0].points.iter().copied());
        assert_eq!(wires[0].points, want);
        let (want_second, _) = points_to_ds(dec.polylines[1].points.iter().copied());
        assert_eq!(wires[1].points, want_second);
    }

    /// Polylines sharing a style join into one NaN-separated buffer, exactly
    /// as the per-style copy did.
    #[test]
    fn shared_styles_still_join_with_separators() {
        let mut document = document::Document::new();
        let mut dec = convert::proxy_graphics::Decoded::default();
        dec.polylines.push(run(&[(0.0, 0.0), (1.0, 0.0)]));
        dec.polylines.push(run(&[(2.0, 0.0), (3.0, 0.0)]));
        let wires = wires_for(&document, &dec);
        assert_eq!(wires.len(), 1);
        let mut joined = dec.polylines[0].points.as_ref().clone();
        joined.push([f64::NAN; 3]);
        joined.extend(dec.polylines[1].points.iter());
        let (want, _) = points_to_ds(joined.iter().copied());
        let bits = |v: &[[f32; 3]]| v.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>();
        assert_eq!(bits(&wires[0].points), bits(&want));
    }
}

#[cfg(test)]
pub(crate) mod proxy_text_tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    const HEIGHT: f64 = 9.0;

    /// A styled text record (38) at (`x`, 0) along `angle`, naming the
    /// typeface and the font file it is set in.
    pub(crate) fn label(
        text: &str,
        x: f64,
        angle: f64,
        typeface: &str,
        file: &str,
    ) -> (u32, Vec<u8>) {
        let mut data = Vec::new();
        let string = |data: &mut Vec<u8>, text: &str| {
            data.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            data.resize(data.len().next_multiple_of(4), 0);
        };
        let (sin, cos) = angle.sin_cos();
        data.extend(
            [x, 0.0, 0.0, 0.0, 0.0, 1.0, cos, sin, 0.0]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        );
        string(&mut data, text);
        data.extend([0; 8]); // length, raw flag
        data.extend(
            [HEIGHT, 1.0, 0.0, 1.0]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        );
        data.extend([0; 20 + 16]); // style flags; bold, italic, charset, pitch
        string(&mut data, typeface);
        string(&mut data, file);
        string(&mut data, "");
        (38, data)
    }

    /// What an application object whose saved display is `records` draws.
    fn drawn(records: &[(u32, Vec<u8>)]) -> Vec<WireModel> {
        let mut body = Vec::new();
        for (kind, data) in records {
            body.extend_from_slice(&(8 + data.len() as u32).to_le_bytes());
            body.extend_from_slice(&kind.to_le_bytes());
            body.extend_from_slice(data);
        }
        let mut blob = (8 + body.len() as u32).to_le_bytes().to_vec();
        blob.extend_from_slice(&(records.len() as u32).to_le_bytes());
        blob.extend(body);
        let mut entity = EntityType::Unknown(Box::new(document::entities::UnknownEntity::new("ACME_NOTE")));
        entity.common_mut().handle = Handle::new(1);
        entity.common_mut().graphic_data = Some(blob);
        tessellate_entity(
            &document::Document::new(),
            &HashSet::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            &entity,
            None,
            None,
            None,
            None,
            &HashSet::default(),
            Default::default(),
        )
    }

    /// The family of the bundled web font, renamed (same length) so that no
    /// installed font answers to it: it has one upright regular face.
    pub(crate) fn family() -> String {
        let mut bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fonts/latin.ttf"
        ))
        .expect("bundled web font");
        let wide = |text: &str| {
            text.encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<u8>>()
        };
        for (from, to) in [
            (b"Noto Sans".to_vec(), b"Proxytest".to_vec()),
            (wide("Noto Sans"), wide("Proxytest")),
        ] {
            while let Some(at) = bytes.windows(from.len()).position(|window| window == from) {
                bytes[at..at + to.len()].copy_from_slice(&to);
            }
        }
        crate::text::sysfont::register_font_file("ProxyText-Test.ttf", &bytes)
            .expect("a face")
            .0
    }

    /// The corners of the glyphs of `wires`, all of them filled ones.
    fn filled_glyphs(wires: &[WireModel]) -> Vec<[f64; 2]> {
        assert!(
            wires.iter().all(|wire| wire.points.is_empty()),
            "no letter is an outline"
        );
        let corners = wires.iter().flat_map(|wire| wire.text_verts.iter());
        corners
            .inspect(|corner| assert_eq!(corner.pen, 0.0, "a stroke glyph"))
            .map(|corner| [0, 1].map(|i| corner.pos[i] as f64 + corner.pos_low[i] as f64))
            .collect()
    }

    /// A label that names a TrueType face by its family alone, as well as one
    /// that names its file, is drawn in that face with filled letters, laid
    /// out and turned as a text in it is.
    #[test]
    fn a_label_is_drawn_in_the_typeface_it_names() {
        let family = family();
        for angle in [0.0, FRAC_PI_2, PI] {
            for (typeface, file) in [(family.as_str(), ""), ("", "ProxyText-Test.ttf")] {
                let drawn = filled_glyphs(&drawn(&[label("Wall 12", 5.0, angle, typeface, file)]));
                let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
                    HEIGHT as f32,
                    angle as f32,
                    1.0,
                    0.0,
                    1.0,
                    &family,
                    false,
                    "Wall 12",
                );
                let expected: Vec<_> = quads.iter().flat_map(|quad| quad.corners).collect();
                assert_eq!(drawn.len(), expected.len());
                assert!(!drawn.is_empty());
                for (drawn, [x, y]) in drawn.iter().zip(expected) {
                    assert!((drawn[0] - 5.0 - x as f64).abs() < 1e-4);
                    assert!((drawn[1] - y as f64).abs() < 1e-4);
                }
            }
        }
    }

    /// The width factor and the slant of a label are kept; an italic face the
    /// family lacks is stood in for by a slant, as in an MTEXT.
    #[test]
    fn a_label_keeps_its_width_and_slant() {
        let family = family();
        let slanted = crate::text::sysfont::with_style(&family, false, true);
        let expected = |family: &str, width: f32, oblique: f32| {
            let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
                HEIGHT as f32,
                0.0,
                width,
                oblique,
                1.0,
                family,
                false,
                "Wall",
            );
            quads
                .iter()
                .flat_map(|quad| quad.corners)
                .collect::<Vec<_>>()
        };
        let (kind, plain) = label("Wall", 0.0, 0.0, &family, "");
        // Position, normal and direction, the padded string, length and flag.
        let height = 72 + 12 + 8;
        let mut shaped = plain.clone();
        shaped[height + 8..height + 16].copy_from_slice(&0.8f64.to_le_bytes());
        shaped[height + 16..height + 24].copy_from_slice(&0.25f64.to_le_bytes());
        let mut italic = plain;
        italic[height + 32 + 20 + 4] = 1;
        for (data, expected) in [
            (shaped, expected(&family, 0.8, 0.25)),
            (italic, expected(&slanted, 1.0, 0.0)),
        ] {
            let drawn = filled_glyphs(&drawn(&[(kind, data)]));
            assert_eq!(drawn.len(), expected.len());
            for (drawn, [x, y]) in drawn.iter().zip(expected) {
                assert!((drawn[0] - x as f64).abs() < 1e-4 && (drawn[1] - y as f64).abs() < 1e-4);
            }
        }
    }

    /// A label in a stroke font, or in none, is still drawn as lines.
    #[test]
    fn a_label_in_a_stroke_font_stays_lines() {
        for file in ["txt.shx", ""] {
            let wires = drawn(&[label("Wall 12", 0.0, 0.0, "", file)]);
            assert!(wires.iter().any(|wire| !wire.points.is_empty()), "{file}");
            assert!(
                wires.iter().all(|wire| wire.text_verts.is_empty()),
                "{file}"
            );
        }
    }

    /// The letters lie over the area filled behind them.
    #[test]
    fn a_label_lies_over_its_mask() {
        let mut square = 4u32.to_le_bytes().to_vec();
        for [x, y] in [[0.0, 0.0], [50.0, 0.0], [50.0, 9.0], [0.0, 9.0f64]] {
            square.extend([x, y, 0.0].into_iter().flat_map(f64::to_le_bytes));
        }
        let fill_on = (20, 1u32.to_le_bytes().to_vec());
        let wires = drawn(&[
            fill_on,
            (7, square),
            label("Wall 12", 0.0, 0.0, &family(), ""),
        ]);
        let rank = |is: &dyn Fn(&WireModel) -> bool| {
            wires
                .iter()
                .find(|wire| is(wire))
                .expect("a wire")
                .depth_override()
        };
        assert!(
            rank(&|wire| !wire.fill_tris.is_empty()) < rank(&|wire| !wire.text_verts.is_empty())
        );
    }
}
