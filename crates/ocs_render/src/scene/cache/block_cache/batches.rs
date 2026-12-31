//! Grouping the wires of an expansion by style, one buffer each.

use super::*;

/// Style fingerprint used to group local wires into a single GPU buffer.
/// f32 fields are bit-cast to u32 to make the key Hash + Eq.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct StyleKey {
    pub(super) plot_member: Option<Handle>,
    /// Keep identical geometry on different effective layers in distinct
    /// batches; a finalized WireModel has only one layer attribution.
    pub(super) effective_layer: Option<Arc<str>>,
    /// Likewise for the references a wire is drawn through.
    pub(super) container_layers: Option<Arc<[Arc<str>]>>,
    pub(super) color: [u32; 4],
    pub(super) contrast_bg: Option<[u32; 4]>,
    pub(super) preserve_color: bool,
    pub(super) canvas_color: bool,
    pub(super) pattern_length: u32,
    pub(super) pattern: [u32; 8],
    pub(super) line_weight_px: u32,
    pub(super) source_length: u32,
    /// Wide-polyline band width (bit-cast). Keeps bands of different widths — and
    /// bands vs thin wires of the same colour/style — in separate batches so the
    /// finalized WireModel carries one correct `world_width`.
    pub(super) world_width: u32,
    pub(super) point_marker: Option<PointMarkerKey>,
    pub(super) aci: u8,
    pub(super) plinegen: bool,
    /// Marks batches that emit only `fill_tris` with no wire `points`. The
    /// face3d pipeline uses `wire.points.is_empty()` as the "skip dim"
    /// discriminator, so greek fills must stay in their own batches even
    /// when their color/style would otherwise collide with regular wires.
    pub(super) is_fill_only: bool,
    /// Part of the batch key so planar SOLID fills remain independently
    /// switchable after block geometry is merged by style.
    pub(super) fill_is_2d_solid: bool,
    /// Bit-cast direction a planar SOLID was drawn with, so solids drawn in
    /// different directions stay in batches of their own.
    pub(super) solid_normal: Option<[u32; 3]>,
    pub(super) fill_is_3d: bool,
    pub(super) snap_only: bool,
    pub(super) dash_closure: DashClosure,
    pub(super) region_boundary_click: bool,
    pub(super) plot_visible: bool,
    pub(super) hide_unselected: bool,
    /// Bit-cast composed block-local depth for band wires (`0` = no override).
    /// Keeps bands of different in-block draw ranks in separate batches so
    /// each finalized WireModel carries one correct `depth_override`.
    pub(super) depth_bits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct PointMarkerKey {
    pub(super) origin: [u64; 3],
    pub(super) normal: [u64; 3],
    pub(super) axis_x: [u64; 3],
    pub(super) axis_y: [u64; 3],
    pub(super) viewport_percent: u32,
}

#[derive(Default, Debug)]
pub(super) struct BatchEntry {
    pub(super) plot_member: Option<Handle>,
    pub(super) effective_layer: Option<Arc<str>>,
    pub(super) container_layers: Option<Arc<[Arc<str>]>>,
    pub(super) color: [f32; 4],
    pub(super) contrast_bg: Option<[f32; 4]>,
    pub(super) preserve_color: bool,
    pub(super) canvas_color: bool,
    pub(super) pattern_length: f32,
    pub(super) pattern: [f32; 8],
    pub(super) line_weight_px: f32,
    pub(super) pattern_stations: Vec<f32>,
    pub(super) pattern_station_segments: Vec<i32>,
    pub(super) pattern_station_pieces: Vec<PatternStationPiece>,
    pub(super) source_length: f32,
    pub(super) world_width: f32,
    /// Per-point band widths, aligned with `points`, once any member of the
    /// batch tapers; members appended before that are back-filled with the
    /// batch's constant `world_width`. Empty = every member is a constant band.
    pub(super) taper_widths: Vec<f32>,
    pub(super) point_marker: Option<PointMarker>,
    pub(super) aci: u8,
    pub(super) plinegen: bool,
    /// Composed block-local draw-order offset for a band batch (see
    /// `WireModel::depth_override`). `None` for every other batch.
    pub(super) local_depth: Option<f32>,
    pub(super) points: Vec<[f32; 3]>,
    pub(super) points_low: Vec<[f32; 3]>,
    pub(super) snap_pts: Vec<(glam::DVec3, SnapHint)>,
    pub(super) key_vertices: Vec<[f64; 3]>,
    pub(super) tangent_geoms: Vec<TangentGeom>,
    pub(super) fill_tris: Vec<[f32; 3]>,
    /// Double-single low residual paired with `fill_tris`, so block fills stay
    /// precise at UTM-scale coordinates (the renderer's relative-to-eye path
    /// reconstructs `high + low`). Without it absolute f32 fills quantize to
    /// ~0.5 m and the greek-text rectangles shear.
    pub(super) fill_tris_low: Vec<[f32; 3]>,
    pub(super) fill_is_3d: bool,
    pub(super) fill_is_2d_solid: bool,
    pub(super) solid_normal: Option<[f32; 3]>,
    pub(super) snap_only: bool,
    pub(super) dash_closure: DashClosure,
    pub(super) region_boundary_click: bool,
    pub(super) plot_visible: bool,
    pub(super) hide_unselected: bool,
    pub(super) follows_scale: bool,
    pub(super) text_halo: bool,
    /// Accumulated thickness-wall pick geometry, paired high/low like
    /// `fill_tris`. Pick-only — no GPU batch reads this.
    pub(super) pick_tris: Vec<[f32; 3]>,
    pub(super) pick_tris_low: Vec<[f32; 3]>,
    /// Accumulated SDF glyph quads (world space) for block-instance text.
    pub(super) text_verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    pub(super) searchable_text: Vec<crate::display::wire_model::SearchableTextRun>,
    pub(super) min_x: f32,
    pub(super) min_y: f32,
    pub(super) max_x: f32,
    pub(super) max_y: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct NestedPrototypeKey {
    pub(super) block_name: String,
    pub(super) linear: [u64; 9],
    pub(super) style: Vec<u32>,
    pub(super) inherited_layer: Option<Arc<str>>,
    pub(super) container_layers: Option<Arc<[Arc<str>]>>,
    pub(super) selected: bool,
    pub(super) is_xref: bool,
    pub(super) depth_scale: u32,
    pub(super) suppress_root_points: bool,
}

#[derive(Clone, Debug)]
pub(super) struct NestedPrototype {
    pub(super) translation: [f64; 3],
    depth_base: f32,
    /// The wires every further copy repeats one by one.
    pub(super) wires: Arc<Vec<WireModel>>,
    /// The part a further copy carries as one stub wire, and its XY box.
    stubbed: Option<(Arc<Vec<WireModel>>, [f32; 4])>,
}

/// Hard cap on point count for a single batched WireModel. Above this the
/// current batch is finalized (pushed into `closed`) and a fresh one is
/// started under the same style. Each WireModel point becomes ~6 GPU
/// vertices of 96 bytes — 200k points fits well under wgpu's 256 MB
/// per-buffer ceiling.
pub(super) const MAX_POINTS_PER_BATCH: usize = 200_000;

#[derive(Default, Debug)]
pub(super) struct Batches {
    pub(super) by_style: HashMap<StyleKey, BatchEntry>,
    /// Batches that overflowed `MAX_POINTS_PER_BATCH` and have been closed.
    pub(super) closed: Vec<BatchEntry>,
    /// The walked complex linetypes ([`LocalWire::follows_scale`]), open and
    /// closed: a walk never shares a batch with what holds still. Apart from
    /// `by_style`, so the batches of a block that walks nothing come out in
    /// the order they always did.
    pub(super) walks: HashMap<StyleKey, BatchEntry>,
    pub(super) walks_closed: Vec<BatchEntry>,
    /// Already-finalized wires that bypass the point batcher — currently the
    /// clipped output of an XCLIP'd nested insert, which is produced as whole
    /// WireModels by `clip_wires`. Appended verbatim at `finalize` (only their
    /// name/selected flag are stamped to match the host insert).
    pub(super) extra_wires: Vec<WireModel>,
    pub(super) nested_prototypes: HashMap<NestedPrototypeKey, NestedPrototype>,
    /// The plain stroke batched last, for the stroke after it to join.
    pub(super) stroke_run: Option<StrokeRun>,
}

/// Where the last plain stroke went: which definition wire it was (by
/// address, compared and never read), the batch it landed in and its depth.
#[derive(Debug)]
pub(super) struct StrokeRun {
    pub(super) wire: usize,
    pub(super) key: StyleKey,
    pub(super) depth: Option<f32>,
}

/// What the wires of a batch share. See [`BatchEntry`] for each field.
pub(super) struct BatchStyle<'a> {
    pub(super) effective_layer: &'a Arc<str>,
    pub(super) color: [f32; 4],
    pub(super) contrast_bg: Option<[f32; 4]>,
    pub(super) preserve_color: bool,
    pub(super) canvas_color: bool,
    pub(super) pat_len: f32,
    pub(super) pat: [f32; 8],
    pub(super) lw_px: f32,
    pub(super) source_length: f32,
    pub(super) world_width: f32,
    pub(super) point_marker: Option<PointMarker>,
    pub(super) aci: u8,
    pub(super) plinegen: bool,
    pub(super) is_fill_only: bool,
    pub(super) fill_is_2d_solid: bool,
    pub(super) fill_is_3d: bool,
    pub(super) plot_visible: bool,
    pub(super) hide_unselected: bool,
}

impl BatchEntry {
    pub(super) fn new(style: &BatchStyle<'_>) -> Self {
        // `is_fill_only` is part of the StyleKey hash so greek fills never
        // share a batch with regular wires (otherwise the finalized
        // WireModel would have both `points` and `fill_tris`, defeating
        // the face3d-dim discriminator). It isn't stored on the entry
        // itself — the empty `points` field is enough at finalize time.
        Self {
            effective_layer: Some(Arc::clone(style.effective_layer)),
            color: style.color,
            contrast_bg: style.contrast_bg,
            preserve_color: style.preserve_color,
            canvas_color: style.canvas_color,
            pattern_length: style.pat_len,
            pattern: style.pat,
            line_weight_px: style.lw_px,
            source_length: style.source_length,
            world_width: style.world_width,
            point_marker: style.point_marker,
            aci: style.aci,
            plinegen: style.plinegen,
            fill_is_2d_solid: style.fill_is_2d_solid,
            solid_normal: None,
            fill_is_3d: style.fill_is_3d,
            plot_visible: style.plot_visible,
            hide_unselected: style.hide_unselected,
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
            ..Default::default()
        }
    }
}

impl Batches {
    pub(super) fn finalize(self, name: &str, selected: bool, bg_color: [f32; 4]) -> Vec<WireModel> {
        // Convert once: `name.to_string().into()` per wire allocated a heap
        // String even when the name fits WireName's inline form.
        let name: crate::display::wire_model::WireName = name.into();
        let extra = self.extra_wires;
        let mut out: Vec<WireModel> = self
            .closed
            .into_iter()
            .chain(self.by_style.into_values())
            .chain(self.walks_closed)
            .chain(self.walks.into_values())
            .map(|mut b| {
                if b.hide_unselected && !selected {
                    b.points.clear();
                    b.points_low.clear();
                    b.pattern_stations.clear();
                    b.pattern_station_segments.clear();
                    b.pattern_station_pieces.clear();
                }
                let aabb = if b.min_x.is_infinite() {
                    WireModel::UNBOUNDED_AABB
                } else {
                    [b.min_x, b.min_y, b.max_x, b.max_y]
                };
                let contrast_bg = b.contrast_bg.unwrap_or(bg_color);
                // Record what this resolution consumed, so switching layout can
                // redo it for another background instead of re-running the
                // tessellation that produced identical geometry. Skipped when
                // the resolution is a no-op — a preserved colour with no canvas
                // fill looks the same under every background.
                let bg_adapt: crate::display::wire_model::BgAdapt =
                    (b.canvas_color || !b.preserve_color).then(|| {
                        Box::new(crate::display::wire_model::BgAdaptInputs {
                            raw_color: b.color,
                            text_raw_colors: if b.preserve_color {
                                Vec::new()
                            } else {
                                b.text_verts.iter().map(|v| v.color).collect()
                            },
                            contrast_bg: b.contrast_bg,
                            canvas_color: b.canvas_color,
                            preserve_color: b.preserve_color,
                        })
                    });
                let color = if b.canvas_color {
                    bg_color
                } else if b.preserve_color {
                    b.color
                } else {
                    crate::scene::view::render::adapt_to_bg(b.color, contrast_bg)
                };
                if !b.preserve_color {
                    for vertex in &mut b.text_verts {
                        vertex.color =
                            crate::scene::view::render::adapt_to_bg(vertex.color, contrast_bg);
                    }
                }
                // Glyph quads stay at neutral depth on purpose: the per-wire
                // depth_override (b.local_depth) is composed with the insert's
                // scene-graph level at upload time (wire_draw_depth:
                // depths[insert] + override * half), the same place the
                // wipeout/hatch fills get theirs. Baking the raw child rank
                // into the vertices here would double-count it in per-block
                // label units — for a negative rank that sinks the text below
                // its own block's wipes instead of ahead of them.
                if !b.pattern_stations.is_empty() {
                    b.pattern_stations = encode_pattern_stations(
                        std::mem::take(&mut b.pattern_stations),
                        b.source_length,
                        &b.pattern_station_segments,
                        &b.pattern_station_pieces,
                    );
                }
                WireModel {
                    bg_adapt,
                    point_marker: b.point_marker.map(Box::new),
                    world_width: b.world_width,
                    display_visible: !b.snap_only && (!b.hide_unselected || selected),
                    snap_only: b.snap_only,
                    region_boundary_click: b.region_boundary_click,
                    plot_visible: b.plot_visible,
                    fill_is_3d: b.fill_is_3d,
                    fill_is_2d_solid: b.fill_is_2d_solid,
                    dash_closure: b.dash_closure,
                    name: name.clone(),
                    color,
                    selected,
                    line_weight_px: b.line_weight_px,
                    aci: b.aci,
                    aabb,
                    plinegen: b.plinegen,
                    style: crate::display::wire_model::WireStyle {
                        effective_layer: b.effective_layer,
                        container_layers: b.container_layers,
                        block_member: b
                            .plot_member
                            .and_then(|h| std::num::NonZeroU64::new(h.value())),
                        pattern_length: b.pattern_length,
                        pattern: b.pattern,
                        depth_override: b.local_depth,
                        follows_scale: b.follows_scale,
                        text_halo: b.text_halo,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::scene::WireGeom {
                        points: b.points.into(),
                        points_low: b.points_low.into(),
                        key_vertices: b.key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts: b.snap_pts,
                            tangent_geoms: b.tangent_geoms,
                            taper_widths: b.taper_widths,
                            pattern_stations: b.pattern_stations,
                            text_verts: b.text_verts,
                            searchable_text: b.searchable_text,
                            pick_tris: b.pick_tris,
                            pick_tris_low: b.pick_tris_low,
                            fill_tris: b.fill_tris,
                            fill_tris_low: b.fill_tris_low,
                            solid_normal: b.solid_normal,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                }
            })
            .collect();
        append_extra_wires(&mut out, extra, &name, selected);
        out
    }
}

// Clipped nested-insert wires are already whole WireModels. Stamp the
// host insert's name/selection so picking maps them back correctly.
pub(super) fn append_extra_wires(
    out: &mut Vec<WireModel>,
    extra: Vec<WireModel>,
    name: &crate::display::wire_model::WireName,
    selected: bool,
) {
    for mut w in extra {
        w.name = name.clone();
        w.selected = selected;
        out.push(w);
    }
}

pub(super) fn style_key(style: &BatchStyle<'_>, local_depth: Option<f32>) -> StyleKey {
    StyleKey {
        plot_member: None,
        effective_layer: Some(Arc::clone(style.effective_layer)),
        container_layers: None,
        color: style.color.map(f32::to_bits),
        contrast_bg: style.contrast_bg.map(|color| color.map(f32::to_bits)),
        preserve_color: style.preserve_color,
        canvas_color: style.canvas_color,
        pattern_length: style.pat_len.to_bits(),
        pattern: style.pat.map(f32::to_bits),
        line_weight_px: style.lw_px.to_bits(),
        source_length: style.source_length.to_bits(),
        world_width: style.world_width.to_bits(),
        point_marker: style.point_marker.map(|marker| PointMarkerKey {
            origin: marker.origin.to_array().map(f64::to_bits),
            normal: marker.normal.to_array().map(f64::to_bits),
            axis_x: marker.axis_x.to_array().map(f64::to_bits),
            axis_y: marker.axis_y.to_array().map(f64::to_bits),
            viewport_percent: marker.viewport_percent.to_bits(),
        }),
        aci: style.aci,
        plinegen: style.plinegen,
        is_fill_only: style.is_fill_only,
        fill_is_2d_solid: style.fill_is_2d_solid,
        solid_normal: None,
        fill_is_3d: style.fill_is_3d,
        snap_only: false,
        dash_closure: DashClosure::Open,
        region_boundary_click: false,
        plot_visible: style.plot_visible,
        hide_unselected: style.hide_unselected,
        depth_bits: local_depth.map_or(0, f32::to_bits),
    }
}

impl NestedPrototype {
    pub(super) fn new(wires: Vec<WireModel>, translation: [f64; 3], depth_base: f32) -> Self {
        // Further copies carry the block-drawn part as one stub instead
        // of a wire per primitive (#1698).
        let (stubbed, repeated): (Vec<_>, Vec<_>) = wires.into_iter().partition(stubbable);
        let stubbed = (!stubbed.is_empty()).then(|| {
            let aabb = crate::display::instance_model::prototype_aabb(&stubbed);
            (Arc::new(stubbed), aabb)
        });
        Self {
            translation,
            depth_base,
            wires: Arc::new(repeated),
            stubbed,
        }
    }

    pub(super) fn append(&self, out: &mut Vec<WireModel>, translation: [f64; 3], depth: f32) {
        let delta = std::array::from_fn(|axis| translation[axis] - self.translation[axis]);
        let depth_delta = depth - self.depth_base;
        out.extend(self.wires.iter().map(|wire| {
            let mut wire = translated_prototype_wire(wire, "", delta);
            crate::display::instance_model::shift_depth(&mut wire, depth_delta);
            wire
        }));
        if let Some((prototype, aabb)) = &self.stubbed {
            out.push(crate::display::instance_model::stub_wire(
                Arc::clone(prototype),
                *aabb,
                delta,
                depth_delta,
            ));
        }
    }
}
