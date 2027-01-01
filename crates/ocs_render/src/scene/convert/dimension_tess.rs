// Dimension tessellation.

use crate::display::dim_geom::{add_polyline, add_segment, ArrowKind, DimGeom};
use crate::display::tess_util::aci_to_rgba;
use crate::display::wire_model::WireModel;
use crate::entities::dim_inspect::Inspection;
use crate::entities::dimension::*;
use crate::scene::convert::tessellate::arrow_from_block_with_deferred_hatch;
use document::entities::Dimension;
use document::tables::DimStyle;
use document::types::{Color as AcadColor, Vector3};
use document::{Document, EntityType, Handle};
use glam::Vec3;

pub trait DimensionTess {
    #[allow(clippy::too_many_arguments)]
    fn tessellate(
        &self,
        document: &Document,
        handle: Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        selected_set: &rustc_hash::FxHashSet<document::Handle>,
        active_viewport: Option<document::Handle>,
        bg_color: [f32; 4],
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        reference_only: &rustc_hash::FxHashSet<document::Handle>,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Vec<WireModel>;
}

impl DimensionTess for Dimension {
    #[allow(clippy::too_many_arguments)]
    fn tessellate(
        &self,
        document: &Document,
        handle: Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        selected_set: &rustc_hash::FxHashSet<document::Handle>,
        active_viewport: Option<document::Handle>,
        bg_color: [f32; 4],
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        reference_only: &rustc_hash::FxHashSet<document::Handle>,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Vec<WireModel> {
        tessellate_dimension_inner(
            document,
            handle,
            self,
            selected,
            entity_color,
            line_weight_px,
            anno_scale,
            selected_set,
            active_viewport,
            bg_color,
            view_aabb,
            world_per_pixel,
            reference_only,
            display_options,
        )
    }
}

/// The style values a dimension draws with, the lengths at the dimension's
/// scale.
struct StyleSizes {
    dimasz_raw: f64,
    dimexo: f32,
    dimexe: f32,
    dim_txt: f64,
    dimtsz_raw: f64,
    dimsah: bool,
    dimse1: bool,
    dimse2: bool,
    dimsd1: bool,
    dimsd2: bool,
    dimdle: f32,
    dimfxl: f32,
    dimfxlon: bool,
    dimsoxd: bool,
    dimcen: f32,
}

impl StyleSizes {
    /// What a dimension without a style draws with.
    const NONE: Self = Self {
        dimasz_raw: 0.18,
        dimexo: 0.0,
        dimexe: 0.0,
        dim_txt: 2.5,
        dimtsz_raw: 0.0,
        dimsah: false,
        dimse1: false,
        dimse2: false,
        dimsd1: false,
        dimsd2: false,
        dimdle: 0.0,
        dimfxl: 1.0,
        dimfxlon: false,
        dimsoxd: false,
        dimcen: 0.09,
    };

    fn of(s: &DimStyle, dim_scale: f64) -> Self {
        Self {
            dimasz_raw: s.dimasz * dim_scale,
            dimexo: (s.dimexo * dim_scale) as f32,
            dimexe: (s.dimexe * dim_scale) as f32,
            dim_txt: s.dimtxt * dim_scale,
            dimtsz_raw: s.dimtsz * dim_scale,
            dimsah: s.dimsah,
            dimse1: s.dimse1,
            dimse2: s.dimse2,
            dimsd1: s.dimsd1,
            dimsd2: s.dimsd2,
            dimdle: (s.dimdle * dim_scale) as f32,
            dimfxl: (s.dimfxl * dim_scale) as f32,
            dimfxlon: s.dimfxlon,
            dimsoxd: s.dimsoxd,
            dimcen: (s.dimcen * dim_scale) as f32,
        }
    }
}

/// The two arrowheads of a dimension. Selection precedence:
///   1. DIMTSZ>0 → oblique tick (overrides arrow blocks).
///   2. Radius and large-radius dimensions → DIMLDRBLK.
///   3. DIMSAH false → DIMBLK on both ends.
///   4. DIMSAH true  → DIMBLK1 (first end), DIMBLK2 (second end).
///
/// Unknown / NULL block handles fall back to ClosedFilled.
fn dimension_arrows(
    document: &Document,
    dim: &Dimension,
    style: Option<&DimStyle>,
    dimtsz_raw: f64,
    dimasz: f32,
    dimsah: bool,
) -> (ArrowKind, ArrowKind) {
    let defer_arrow_hatches = {
        let name = dim.base().block_name.trim();
        let mut memo = std::collections::HashMap::new();
        !name.is_empty()
            && crate::scene::render_graph::block_contains_hatch(document, name, &mut memo)
    };
    if dimtsz_raw > 1e-9 {
        let t = ArrowKind::Tick {
            size: (dimtsz_raw as f32).max(0.001),
            width: 0.0,
        };
        (t.clone(), t)
    } else if let Some(s) = style {
        if matches!(dim, Dimension::Radius(_) | Dimension::LargeRadial(_)) {
            let handle = crate::entities::dim_override::handle(
                &dim.base().common.extended_data,
                crate::entities::dim_override::DIMLDRBLK,
            )
            .unwrap_or(s.dimldrblk);
            let arrow =
                arrow_from_block_with_deferred_hatch(document, handle, dimasz, defer_arrow_hatches);
            (arrow.clone(), arrow)
        } else if matches!(dim, Dimension::Diameter(_)) {
            let data = &dim.base().common.extended_data;
            let first =
                crate::entities::dim_override::handle(data, crate::entities::dim_override::DIMBLK1)
                    .unwrap_or(if dimsah { s.dimblk1 } else { s.dimblk });
            let second =
                crate::entities::dim_override::handle(data, crate::entities::dim_override::DIMBLK2)
                    .unwrap_or(if dimsah { s.dimblk2 } else { s.dimblk });
            (
                arrow_from_block_with_deferred_hatch(document, first, dimasz, defer_arrow_hatches),
                arrow_from_block_with_deferred_hatch(document, second, dimasz, defer_arrow_hatches),
            )
        } else if dimsah {
            (
                arrow_from_block_with_deferred_hatch(
                    document,
                    s.dimblk1,
                    dimasz,
                    defer_arrow_hatches,
                ),
                arrow_from_block_with_deferred_hatch(
                    document,
                    s.dimblk2,
                    dimasz,
                    defer_arrow_hatches,
                ),
            )
        } else {
            let a = arrow_from_block_with_deferred_hatch(
                document,
                s.dimblk,
                dimasz,
                defer_arrow_hatches,
            );
            (a.clone(), a)
        }
    } else {
        let a = ArrowKind::Triangle {
            size: dimasz,
            filled: true,
            size_mul: 1.0,
        };
        (a.clone(), a)
    }
}

/// DIMTMOVE=1 connects the dimension line to rendered text.
fn connect_moved_text(
    dim_lines: &mut Vec<[f32; 3]>,
    dim: &Dimension,
    style: Option<&DimStyle>,
    dim_txt: f64,
    text_layout: DimensionTextLayout,
    moved_text: Option<&MovedText>,
) {
    if let Some(s) = style {
        if let Some(moved) = moved_text {
            for (start, end) in &moved.lines {
                add_segment(dim_lines, vec3_local(*start), vec3_local(*end));
            }
        } else if s.dimtmove == 1 {
            if let Some((anchor, txt, under_text)) = dimtmove_leader_endpoints(dim, text_layout) {
                let gap = dim_txt as f32 * 0.5;
                if under_text || (txt - anchor).length() > gap * 2.0 {
                    add_segment_with_text_break(
                        dim_lines,
                        anchor,
                        txt,
                        text_layout.break_box,
                    );
                }
            }
        }
        // DIMUPT governs interactive creation-time text placement; saved
        // geometry already carries the resulting position.
        let _ = s.dimupt;
        let _ = s.dimarcsym;
        // DIMUNIT is the obsolete pre-R2000 linear unit format; DIMLUNIT
        // supersedes it. Read but not honoured.
        let _ = s.dimunit;
    }
}

/// Break the dimension line at `point` with its jog symbol.
fn jog_dimension_line(
    dim_lines: &mut Vec<[f32; 3]>,
    document: &Document,
    dim: &Dimension,
    style: Option<&DimStyle>,
    dim_txt: f64,
    point: Vector3,
) {
    let jog_angle = style
        .map(|style| style.dimjogang as f32)
        .unwrap_or(std::f32::consts::FRAC_PI_4);
    // The jog is as tall as the style's jog height factor times the text
    // height: its two sides rise by tan(angle / 2) of their run.
    let jog_height = style.map_or(1.5, |style| {
        crate::scene::creation_style::dim_style_extras(document, style.handle).jog_height
    }) as f32
        * dim_txt as f32;
    let rise = (jog_angle * 0.5).tan().abs().max(0.35);
    apply_dimension_jog(
        dim_lines,
        vec3_local(point),
        vec3_local(dim.base().normal),
        jog_height * 0.5 / rise,
        jog_angle,
    );
}

/// What every wire of one dimension carries.
#[derive(Clone, Copy)]
struct PartStyle<'a> {
    name: &'a str,
    selected: bool,
}

impl PartStyle<'_> {
    /// The extension lines, `patterns` being the dashes of the first and the
    /// second.
    fn extension_wires(
        self,
        lines: Vec<[f32; 3]>,
        ext2_start: Option<usize>,
        patterns: [(f32, [f32; 8]); 2],
        color: [f32; 4],
        line_weight_px: f32,
    ) -> Vec<WireModel> {
        let wire = |points: Vec<[f32; 3]>, (pattern_length, pattern): (f32, [f32; 8])| WireModel {
            name: self.name.into(),
            color,
            selected: self.selected,
            line_weight_px,
            style: crate::display::wire_model::WireStyle {
                pattern_length,
                pattern,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: points.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // If ext1 and ext2 have different linetypes, split into two wires so
        // each can carry its own pattern. Otherwise emit as a single wire.
        let [first, second] = patterns;
        if first == second {
            return vec![wire(lines, first)];
        }
        let (ext1, ext2) = match ext2_start {
            Some(split) => {
                let (first, second) = lines.split_at(split);
                let start = usize::from(second.first().is_some_and(|point| point[0].is_nan()));
                (first.to_vec(), second[start..].to_vec())
            }
            None => split_ext_lines(&lines),
        };
        [(ext1, first), (ext2, second)]
            .into_iter()
            .filter(|(points, _)| !points.is_empty())
            .map(|(points, pattern)| wire(points, pattern))
            .collect()
    }

    /// Closed lines or a symbol in the text's colour.
    fn text_line_wire(self, points: Vec<[f32; 3]>, text_color: [f32; 4]) -> WireModel {
        WireModel {
            name: self.name.into(),
            color: if self.selected {
                WireModel::SELECTED
            } else {
                text_color
            },
            selected: self.selected,
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: points.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The fill behind the text: DIMTFILL 1=drawing background (mask),
    /// 2=DIMTFILLCLR.
    fn text_fill_wire(self, s: &DimStyle, rect: Vec<[f32; 3]>, bg_color: [f32; 4]) -> WireModel {
        let fill_color = if self.selected {
            WireModel::SELECTED
        } else if s.dimtfill == 1 {
            // Drawing-background fill: mask out geometry behind the text.
            bg_color
        } else {
            let c = AcadColor::from_index(s.dimtfillclr);
            aci_to_rgba(&c)
        };
        WireModel {
            // The background mask follows the canvas on screen and
            // plots as the paper.
            bg_adapt: (!self.selected && s.dimtfill == 1).then(|| {
                Box::new(crate::display::wire_model::BgAdaptInputs {
                    raw_color: fill_color,
                    canvas_color: true,
                    preserve_color: true,
                    ..Default::default()
                })
            }),
            name: self.name.into(),
            color: fill_color,
            selected: self.selected,
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                // fill_tris_low intentionally empty: this fill renders on the
                // top-level path, where consumers (face3d_gpu, xclip) treat a
                // short low half as all-zero, so it draws at f32 precision
                // (sub-metre error at UTM scale) — not a crash. Follow-up:
                // double-single-split via points_to_ds to match emit_wire.
                extras: crate::display::wire_model::WireExtras {
                    fill_tris: rect,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
}

/// Arrowhead edges and strokes, styled after the dimension line's wire.
fn arrow_stroke_wires(
    line: &WireModel,
    arrow_lines: &[[f32; 3]],
    fill: &[[f32; 3]],
    lw_dim: f32,
) -> Vec<WireModel> {
    let mut wires = Vec::new();
    let mut arrows = line.clone();
    let (edges, strokes) = crate::display::dim_geom::split_fill_edges(arrow_lines, fill);
    arrows.set_dash_pattern(0.0, [0.0; 8]);
    if let Some(extras) = arrows.geom_mut().extras.as_deref_mut() {
        extras.fill_tris.clear();
        extras.snap_pts.clear();
        extras.tangent_geoms.clear();
        if extras.is_empty() {
            arrows.geom_mut().extras = None;
        }
    }
    arrows.node_snap_from_dot = false;
    arrows.tangent_from_points = false;
    arrows.key_vertices = Vec::new();
    // What frames a fill has no weight of its own.
    for (points, weight) in [(edges, 0.0), (strokes, lw_dim)] {
        if !points.is_empty() {
            let mut part = arrows.clone();
            part.points = points.into();
            part.line_weight_px = weight;
            wires.push(part);
        }
    }
    wires
}

/// A dimension in the local frame its lines are built in.
struct LocalDimension<'a> {
    document: &'a Document,
    handle: Handle,
    /// The dimension as stored, in the drawing's own coordinates.
    source_dim: &'a Dimension,
    /// The same dimension relative to `origin`.
    dim: &'a Dimension,
    origin: Vector3,
    style: Option<&'a DimStyle>,
    dim_scale: f64,
}

/// The colours of the dimension line with its arrows, the extension lines
/// and the text.
#[derive(Clone, Copy)]
struct PartColors {
    dim: [f32; 4],
    ext: [f32; 4],
    text: [f32; 4],
}

impl LocalDimension<'_> {
    fn text_height(&self) -> f64 {
        self.style
            .map_or(StyleSizes::NONE, |s| StyleSizes::of(s, self.dim_scale))
            .dim_txt
    }

    /// The lines and arrowheads.
    fn geometry(&self) -> DimGeom {
        let Self {
            document,
            handle,
            source_dim,
            dim,
            origin,
            style,
            dim_scale,
        } = *self;
        let StyleSizes {
            dimasz_raw,
            dimexo,
            dimexe,
            dim_txt,
            dimtsz_raw,
            dimsah,
            dimse1,
            dimse2,
            dimsd1,
            dimsd2,
            dimdle,
            dimfxl,
            dimfxlon,
            dimsoxd,
            dimcen,
        } = style.map_or(StyleSizes::NONE, |s| StyleSizes::of(s, dim_scale));

        let dimasz = (dimasz_raw as f32).max(0.001);
        let (arrow1, arrow2) = dimension_arrows(document, dim, style, dimtsz_raw, dimasz, dimsah);

        let text_layout = dimension_text_layout(dim, style, dim_txt, dim_scale, Some(document));
        let moved_text = dimtmove_one_text(dim, style, dim_txt, dim_scale, Some(document));
        // Text out on its own leader leaves the dimension line as DIMTMOVE 2
        // does: no line chasing it, no turn toward it.
        let text_movement = if moved_text
            .as_ref()
            .is_some_and(|moved| !moved.lines.is_empty())
        {
            2
        } else {
            style.map(|s| s.dimtmove).unwrap_or(0)
        };

        let mut geom = dimension_geometry(
            dim,
            &arrow1,
            &arrow2,
            DimLineParams {
                dimexo,
                dimexe,
                dimdle,
                dimfxl,
                dimfxlon,
                dimsoxd,
                dimcen,
                // Oblique-stroke and architectural-tick arrow blocks are ticks
                // too: they sit on the extension line and need no room of their
                // own, and DIMDLE applies to them. Given arrow-sized room, an
                // 18-long dimension flipped its strokes outside (#898).
                ticks: dimtsz_raw > 1e-9
                    || (matches!(arrow1, ArrowKind::Tick { .. })
                        && matches!(arrow2, ArrowKind::Tick { .. })),
                tick_ends: [&arrow1, &arrow2]
                    .map(|arrow| dimtsz_raw > 1e-9 || matches!(arrow, ArrowKind::Tick { .. })),
                arrow_len: dimasz,
                text_width: text_layout.width,
                text_height: dim_txt as f32,
                constraint: dynamic_constraint_dimension(dim),
                dimatfit: style.map(|s| s.dimatfit).unwrap_or(3),
                dimtix: style.is_some_and(|s| s.dimtix),
                dimtofl: style.map(|s| s.dimtofl).unwrap_or(false),
                flip1: dim.base().flip_arrow1,
                flip2: dim.base().flip_arrow2,
                text_position: text_layout.position,
                horizontal_text: text_layout.horizontal,
                text_lifted: style.map(|s| s.dimtad).unwrap_or(1) != 0 || text_splits_at_line(dim),
                text_below: style.is_some_and(|s| s.dimtad == 4),
                text_movement,
                text_break: text_layout.break_box,
                leader_anchor: stored_text_point(dim)
                    .filter(|point| {
                        style.is_some_and(|s| s.dimtmove == 1)
                            || radial_hook_point(dim, style, *point, dim_txt)
                    })
                    .map(vec3_local),
            },
            SuppressFlags {
                ext1: dimse1,
                ext2: dimse2,
                dim1: dimsd1,
                dim2: dimsd2,
            },
        );

        if !dimse1 {
            if let Some(points) = crate::scene::dimension_assoc::radial_extension_points(
                document,
                handle,
                dimexo as f64,
                dimexe as f64,
            ) {
                let points: Vec<Vec3> = points
                    .into_iter()
                    .map(|point| vec3_local(point_from_origin(point, origin)))
                    .collect();
                add_polyline(&mut geom.ext_lines, &points);
            }
        }

        let lines = &mut geom.dim_lines;
        connect_moved_text(lines, dim, style, dim_txt, text_layout, moved_text.as_ref());
        if let Some(point) = dimension_jog_point(source_dim) {
            let point = point_from_origin(point, origin);
            jog_dimension_line(lines, document, dim, style, dim_txt, point);
        }
        apply_dimension_breaks(document, handle, &mut geom.dim_lines, origin, None);
        // The dimension line ends at a closed arrowhead's base, not under it.
        crate::display::dim_geom::trim_lines_at_arrow_bases(&mut geom.dim_lines, &geom.arrow_bases);
        apply_dimension_breaks(
            document,
            handle,
            &mut geom.ext_lines,
            origin,
            geom.ext2_start.as_mut(),
        );
        geom.origin = origin;
        // Dimension entity fields that the render path doesn't yet use but are
        // preserved on save:
        //   - base.insertion_point: legacy anchor reference; render uses
        //     text_middle_point + dim-line geometry instead.
        //   - base.block_name: generated anonymous block name for
        //     the dim graphics — we re-tessellate so don't need it.
        //   - base.version: DXF format marker (metadata only).
        let _ = (
            dim.base().insertion_point,
            &dim.base().block_name,
            dim.base().version,
        );
        geom
    }

    fn colors(&self, selected: bool, entity_color: [f32; 4]) -> PartColors {
        let Self { dim, style, .. } = *self;
        // Per-spec colours: DIMCLRD (dim/arrows), DIMCLRE (ext), DIMCLRT (text).
        // 0=ByBlock and 256=ByLayer fall through to entity_color. Each honours the
        // per-object ACAD_DSTYLE override (codes 176/177/178) the Properties panel
        // reads and writes, so an edited colour renders without touching the style.
        let xd = &dim.base().common.extended_data;
        let dim = if selected {
            WireModel::SELECTED
        } else {
            resolve_dim_color(
                dim_color_index(
                    xd,
                    crate::entities::dim_override::DIMCLRD,
                    style.map(|s| s.dimclrd).unwrap_or(0),
                ),
                entity_color,
            )
        };
        let ext = if selected {
            WireModel::SELECTED
        } else {
            resolve_dim_color(
                dim_color_index(
                    xd,
                    crate::entities::dim_override::DIMCLRE,
                    style.map(|s| s.dimclre).unwrap_or(0),
                ),
                entity_color,
            )
        };
        let text = if selected {
            entity_color // text wire color set by inner tessellate; keep entity tint
        } else {
            resolve_dim_color(
                dim_color_index(
                    xd,
                    crate::entities::dim_override::DIMCLRT,
                    style.map(|s| s.dimclrt).unwrap_or(0),
                ),
                entity_color,
            )
        };
        PartColors { dim, ext, text }
    }

    /// The extension lines, the dimension line and the arrowheads.
    fn line_wires(
        &self,
        mut geom: DimGeom,
        part: PartStyle<'_>,
        colors: PartColors,
        active_viewport: Option<document::Handle>,
        line_weight_px: f32,
    ) -> Vec<WireModel> {
        let Self {
            document,
            source_dim,
            dim,
            style,
            ..
        } = *self;
        let (dim_color, ext_color) = (colors.dim, colors.ext);
        let snap_pts = dimension_snap_pts(source_dim);
        let key_vertices: Vec<[f64; 3]> = geom
            .dim_lines
            .iter()
            .chain(geom.ext_lines.iter())
            .copied()
            .filter(|p| !(p[0].is_nan() || p[1].is_nan() || p[2].is_nan()))
            // Still in the local frame here; `translate_wire_from_origin` folds
            // the origin in once, together with the wire's point buffers.
            .map(|[x, y, z]| [x as f64, y as f64, z as f64])
            .collect();

        // DIMLWD (dim line + arrows) and DIMLWE (extension lines). ByLayer and
        // ByBlock take the entity's own resolved weight, Default is a width of its
        // own.
        let lineweight = |code: Option<i16>| match code {
            Some(-3) => {
                crate::scene::view::render::lineweight_to_px(&document::types::LineWeight::Default)
            }
            code => resolve_dim_lineweight_px(code.unwrap_or(-2), line_weight_px),
        };
        let lw_dim = lineweight(style.map(|s| s.dimlwd));
        let lw_ext = lineweight(style.map(|s| s.dimlwe));

        // DIMLTEX (dim line) / DIMLTEX1 (ext1) / DIMLTEX2 (ext2) — linetype
        // handles → pattern. Looked up in document.line_types by handle.
        let lt_scale = document.header.linetype_scale as f32 * dim.base().common.linetype_scale as f32;
        let pattern = |line_type: Option<document::types::Handle>| {
            resolve_pattern_by_handle(
                document,
                line_type.unwrap_or(document::types::Handle::NULL),
                &dim.base().common,
                active_viewport,
                lt_scale,
            )
        };
        let (dim_pat_len, dim_pat) = pattern(style.map(|s| s.dimltex_handle));
        let (ext1_pat_len, ext1_pat) = pattern(style.map(|s| s.dimltex1_handle));
        let (ext2_pat_len, ext2_pat) = pattern(style.map(|s| s.dimltex2_handle));

        let mut wires = Vec::new();

        if !geom.ext_lines.is_empty() {
            let patterns = [(ext1_pat_len, ext1_pat), (ext2_pat_len, ext2_pat)];
            let lines = std::mem::take(&mut geom.ext_lines);
            wires.extend(part.extension_wires(lines, geom.ext2_start, patterns, ext_color, lw_ext));
        }

        let fill = geom.arrow_fill.clone();
        wires.push(WireModel {
            name: part.name.into(),
            color: dim_color,
            selected: part.selected,
            line_weight_px: lw_dim,
            style: crate::display::wire_model::WireStyle {
                pattern_length: dim_pat_len,
                pattern: dim_pat,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: geom.dim_lines.into(),
                key_vertices,
                // fill_tris_low intentionally empty: this fill renders on the top-level
                // path, where consumers (face3d_gpu, xclip) treat a short low half as
                // all-zero, so it draws at f32 precision (sub-metre error at UTM scale)
                // — not a crash. Follow-up: double-single-split via points_to_ds to
                // match emit_wire's paired fill path.
                extras: crate::display::wire_model::WireExtras {
                    snap_pts,
                    fill_tris: geom.arrow_fill,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        });
        // Arrowheads and ticks: the dimension line's colour and weight, never
        // its dashes.
        if !geom.arrow_lines.is_empty() {
            if let Some(line) = wires.last() {
                let arrow_lines = std::mem::take(&mut geom.arrow_lines);
                let strokes = arrow_stroke_wires(line, &arrow_lines, &fill, lw_dim);
                wires.extend(strokes);
            }
        }

        // The members of a custom arrow block that keep a colour of their own.
        wires.extend(crate::scene::convert::tessellate::own_colour_arrow_wires(
            &geom.arrow_parts,
            part.name,
            part.selected,
            lw_dim,
            dim_color[3],
            &|p| p.map(f64::from),
        ));
        wires
    }

    /// The arc length symbol, and the fill and the frame of the text.
    fn text_surround_wires(
        &self,
        part: PartStyle<'_>,
        text_color: [f32; 4],
        bg_color: [f32; 4],
        inspected: bool,
    ) -> Vec<WireModel> {
        let Self {
            document,
            dim,
            style,
            dim_scale,
            ..
        } = *self;
        let dim_txt = self.text_height();
        let mut wires = Vec::new();
        if let Some(symbol) = style.and_then(|style| {
            arc_length_symbol_points(
                dim,
                Some(style),
                dim_txt,
                dim_scale,
                style.dimarcsym,
                Some(document),
            )
        }) {
            let mut points = Vec::new();
            add_polyline(&mut points, &symbol);
            wires.push(part.text_line_wire(points, text_color));
        }

        // DIMTFILL: 0=none, 1=drawing background (mask), 2=DIMTFILLCLR.
        if let Some(s) = style {
            if s.dimtfill == 1 || s.dimtfill == 2 {
                if let Some(rect) = text_fill_rect(dim, style, dim_txt, dim_scale, Some(document)) {
                    wires.push(part.text_fill_wire(s, rect, bg_color));
                }
            }
        }

        // A negative DIMGAP denotes the Basic tolerance display: frame the
        // dimension text while keeping the absolute gap as the frame margin.
        if !inspected && style.is_some_and(|s| s.dimgap < 0.0) {
            if let Some(rect) = text_fill_rect(dim, style, dim_txt, dim_scale, Some(document)) {
                let p1 = rect[0];
                let p2 = rect[1];
                let p3 = rect[2];
                let p4 = rect[5];
                wires.push(part.text_line_wire(vec![p1, p2, p2, p3, p3, p4, p4, p1], text_color));
            }
        }
        wires
    }

    /// The text, its inspection parts and its tolerance as entities.
    fn text_entities(&self, inspection: Option<&Inspection>) -> Vec<EntityType> {
        let Self {
            document,
            source_dim,
            dim,
            style,
            dim_scale,
            ..
        } = *self;
        let dim_txt = self.text_height();
        let Some(mut synth_text_entity) =
            dimension_text_entity(source_dim, dim_txt, style, document, dim_scale)
        else {
            return Vec::new();
        };
        // The glyphs take their colour from the text entity itself, which
        // copies the dimension's (usually ByLayer); an explicit DIMCLRT has to
        // be on the entity or the layer colour wins. (#898)
        let text_index = dim_color_index(
            &dim.base().common.extended_data,
            crate::entities::dim_override::DIMCLRT,
            style.map(|s| s.dimclrt).unwrap_or(0),
        );
        if (1..=255).contains(&text_index) {
            synth_text_entity.common_mut().color = AcadColor::from_index(text_index);
        }
        // Tolerance Text rendered separately so DIMTFAC scales its height
        // and DIMTOLJ aligns it vertically against the primary text.
        let tol_entity = dimension_tolerance_entity(source_dim, style, &synth_text_entity, dim_txt);
        let mut text_entities = match inspection {
            Some(inspection) => crate::entities::dim_inspect::layout(
                inspection,
                synth_text_entity,
                document,
                style.map(|s| s.dimgap.abs()).unwrap_or(0.0) * dim_scale,
            ),
            None => vec![synth_text_entity],
        };
        text_entities.extend(tol_entity);
        text_entities
    }
}

#[allow(clippy::too_many_arguments)]
pub fn tessellate_dimension_inner(
    document: &Document,
    handle: Handle,
    dim: &Dimension,
    selected: bool,
    entity_color: [f32; 4],
    line_weight_px: f32,
    anno_scale: f32,
    // LOD hints — when present, synthesised dim text routes through the
    // top-level LOD ladder (baseline / greek / full) instead of the render
    // path so far-out drawings collapse to a colored rect or baseline.
    selected_set: &rustc_hash::FxHashSet<document::Handle>,
    active_viewport: Option<document::Handle>,
    bg_color: [f32; 4],
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    reference_only: &rustc_hash::FxHashSet<document::Handle>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    if let Some((local, normal)) = dimension_in_ocs(dim) {
        let mut wires = tessellate_dimension_inner(
            document,
            handle,
            &local,
            selected,
            entity_color,
            line_weight_px,
            anno_scale,
            selected_set,
            active_viewport,
            bg_color,
            None,
            world_per_pixel,
            reference_only,
            display_options,
        );
        for wire in &mut wires {
            map_wire_ocs_to_wcs(wire, normal);
        }
        return wires;
    }
    let name = handle.value().to_string();
    // (Baked-block fast path moved up into scene::tessellate_entity so the
    // recursive call goes through the LOD ladder, not the kernel path.)

    // Dimension geometry is f32. Tessellate it in a local frame anchored at a
    // point of the dimension, then fold the origin back in as a double-single
    // residual, so dimensions stay glued to their measured points on
    // UTM-scale drawings instead of drifting by up to half a metre.
    let source_dim = dim;
    let origin = dimension_precision_origin(dim);
    let shifted = (origin != Vector3::ZERO).then(|| shift_dimension(dim, origin));
    let dim = shifted.as_ref().unwrap_or(dim);

    let source_style = dimension_source_style(document, dim);
    let effective_style = source_style.map(|style| resolved_dimension_style(style, dim, document));
    let style = effective_style.as_ref();

    // A positive style scale is fixed. A zero style scale uses the multiplier
    // resolved by the scene for the current annotation or viewport context.
    let dim_scale = style
        .map(|s| {
            if s.dimscale > 1e-6 {
                s.dimscale
            } else {
                anno_scale as f64
            }
        })
        .unwrap_or(1.0);

    let local = LocalDimension {
        document,
        handle,
        source_dim,
        dim,
        origin,
        style,
        dim_scale,
    };
    let part = PartStyle {
        name: &name,
        selected,
    };
    let colors = local.colors(selected, entity_color);
    let mut wires = local.line_wires(
        local.geometry(),
        part,
        colors,
        active_viewport,
        line_weight_px,
    );

    // DIMINSPECT: label, value and rate in their own frame.
    let inspection = crate::entities::dim_inspect::read(&dim.base().common.extended_data);
    wires.extend(local.text_surround_wires(part, colors.text, bg_color, inspection.is_some()));

    // Everything above is local-frame geometry: fold the origin back in as a
    // double-single residual. The synthesised text below is built from the
    // original f64 position, so it stays world-space and must not be shifted.
    if origin != Vector3::ZERO {
        for wire in &mut wires {
            translate_wire_from_origin(wire, origin);
        }
    }

    // Route synthesised dim text through tessellate_entity so the
    // baseline/greek/full LOD ladder applies (zoom-out behaviour
    // matches top-level Text / MText). The text already has dim_scale
    // baked into its height, so anno_scale stays 1.0.
    for text_entity in &local.text_entities(inspection.as_ref()) {
        let text_wires = crate::scene::tessellate_entity_dim_text(
            document,
            selected_set,
            active_viewport,
            bg_color,
            1.0,
            text_entity,
            view_aabb,
            world_per_pixel,
            colors.text,
            reference_only,
            display_options,
        );
        for mut w in text_wires {
            w.name = name.clone().into();
            wires.push(w);
        }
    }

    wires
}
