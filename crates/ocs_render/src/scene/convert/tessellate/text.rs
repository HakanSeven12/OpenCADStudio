//! The wires of a text: glyph quads, strokes and fills, the box of a field, and
//! the background and frame of an MTEXT.

use super::entity::{EntityWires, Snaps};
use super::*;
use crate::display::render_entity::{TextPlane, TextStroke};
use crate::display::text_vertex::TextVertex;
use crate::display::wire_model::{
    clean_searchable_text, BgAdaptInputs, SearchableTextRun, WireExtras, WireGeom,
};

fn oriented_text_corners(
    verts: &[crate::display::text_vertex::TextVertex],
    origin: [f64; 2],
    rotation: f64,
    pad: f64,
) -> [[f64; 2]; 4] {
    let (sin_r, cos_r) = rotation.sin_cos();
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for vertex in verts {
        let x = vertex.pos[0] as f64 + vertex.pos_low[0] as f64 - origin[0];
        let y = vertex.pos[1] as f64 + vertex.pos_low[1] as f64 - origin[1];
        let local_x = x * cos_r + y * sin_r;
        let local_y = -x * sin_r + y * cos_r;
        bounds[0] = bounds[0].min(local_x);
        bounds[1] = bounds[1].min(local_y);
        bounds[2] = bounds[2].max(local_x);
        bounds[3] = bounds[3].max(local_y);
    }
    let [left, bottom, right, top] = [
        bounds[0] - pad,
        bounds[1] - pad,
        bounds[2] + pad,
        bounds[3] + pad,
    ];
    let to_world = |x: f64, y: f64| {
        [
            origin[0] + x * cos_r - y * sin_r,
            origin[1] + x * sin_r + y * cos_r,
        ]
    };
    [
        to_world(left, bottom),
        to_world(right, bottom),
        to_world(right, top),
        to_world(left, top),
    ]
}

use crate::entities::field::{BOX_ABOVE as FIELD_BOX_ABOVE, BOX_BELOW as FIELD_BOX_BELOW};

/// FIELDDISPLAY boxes: each field's shown text, one box per line it spans,
/// placed from the text layout itself, in the text's own (rotated) frame —
/// MTEXT and multi-line attributes from the layout's character cells, TEXT
/// and single-line attributes from each line's character cells (the
/// shaper's glyph cells for TrueType fonts and shaped scripts, else the
/// stroke font's advances) — so formatting codes, missing glyphs, shaped or
/// right-to-left scripts before a field do not shift it. A box spans the
/// field's character cells along the line and FIELD_BOX_BELOW /
/// FIELD_BOX_ABOVE across it. `None` when the host's fields cannot be
/// located in its text (the whole text is boxed then).
fn field_run_corner_groups(
    document: &document::Document,
    entity: &EntityType,
    stroke_groups: &[crate::display::render_entity::TextStroke],
    anno: f64,
    ref_origin: [f64; 2],
) -> Option<Vec<[[f64; 2]; 4]>> {
    use crate::entities::text_support::{
        mtext_visible_count, resolve_dxf_special_chars, text_char_cells, GlyphBox,
    };
    let handle = entity.common().handle;
    // Field lines as (origin, rotation, [left, baseline, right, height]) in
    // the origin's frame.
    let mut lines: Vec<([f64; 2], f64, [f64; 4])> = Vec::new();
    // Group a field's layout cells by line (a shared baseline).
    let from_cells = |lines: &mut Vec<([f64; 2], f64, [f64; 4])>,
                      cells: &[GlyphBox],
                      text: &str,
                      spans: &[std::ops::Range<usize>],
                      origin: [f64; 2],
                      rotation: f64|
     -> Option<()> {
        for span in spans {
            let first = mtext_visible_count(text.get(..span.start)?);
            let last = mtext_visible_count(text.get(..span.end)?);
            let mut line: Option<[f64; 4]> = None;
            for b in cells.iter().filter(|b| (first..last).contains(&b.vis)) {
                let [l, base, r, top] = b.local.map(|v| v as f64 * anno);
                let h = top - base;
                line = Some(match line {
                    Some(c) if (c[1] - base).abs() <= 1e-3 * h.max(c[3]) => {
                        [c[0].min(l), c[1], c[2].max(r), c[3].max(h)]
                    }
                    Some(c) => {
                        lines.push((origin, rotation, c));
                        [l, base, r, h]
                    }
                    None => [l, base, r, h],
                });
            }
            lines.extend(line.map(|c| (origin, rotation, c)));
        }
        Some(())
    };
    let multiline_attribute = match entity {
        EntityType::AttributeEntity(a) => crate::entities::attribute::attribute_cells(a, document),
        _ => None,
    };
    match entity {
        EntityType::MText(m) => {
            let spans = document::fields::field_spans(document, handle, &m.value)?;
            let cells = crate::entities::mtext::glyph_boxes(m, document);
            from_cells(
                &mut lines,
                &cells,
                &m.value,
                &spans,
                [m.insertion_point.x, m.insertion_point.y],
                m.rotation,
            )?;
        }
        // A multi-line attribute is laid out like MTEXT.
        EntityType::AttributeEntity(a) if multiline_attribute.is_some() => {
            let spans = document::fields::field_spans(document, handle, &a.value)?;
            let (cells, origin, rotation) = multiline_attribute?;
            from_cells(
                &mut lines,
                &cells,
                &a.value,
                &spans,
                origin,
                rotation as f64,
            )?;
        }
        EntityType::Text(_) | EntityType::AttributeEntity(_) => {
            let text = match entity {
                EntityType::Text(t) => &t.value,
                EntityType::AttributeEntity(a) => &a.value,
                _ => return None,
            };
            let spans = document::fields::field_spans(document, handle, text)?;
            // One laid-out line per line of the value that shows anything, in
            // order; the groups with no run are the lines along the letters.
            let mut runs = stroke_groups.iter().filter_map(|g| Some((g, g.run()?)));
            let mut start = 0;
            for line_text in text.split('\n') {
                let range = start..start + line_text.len();
                start = range.end + 1;
                let resolved = resolve_dxf_special_chars(line_text.trim_end_matches('\r'));
                if resolved.is_empty() {
                    continue;
                }
                let (group, run) = runs.next()?;
                let cells = text_char_cells(&run.font, &resolved, run.height, run.width_factor);
                let char_at = |byte: usize| {
                    line_text
                        .get(..byte)
                        .map_or(0, |head| resolve_dxf_special_chars(head).chars().count())
                };
                for span in &spans {
                    let (a, b) = (span.start.max(range.start), span.end.min(range.end));
                    if a >= b {
                        continue;
                    }
                    let picked = cells
                        .get(char_at(a - range.start)..char_at(b - range.start))
                        .unwrap_or_default();
                    let l = picked.iter().map(|c| c.0).fold(f32::INFINITY, f32::min) as f64;
                    let r = picked.iter().map(|c| c.1).fold(f32::NEG_INFINITY, f32::max) as f64;
                    if l.is_finite() && r.is_finite() {
                        // Glyphs scale about the reference origin.
                        let origin = [
                            (group.origin[0] - ref_origin[0]) * anno + ref_origin[0],
                            (group.origin[1] - ref_origin[1]) * anno + ref_origin[1],
                        ];
                        lines.push((
                            origin,
                            run.rotation as f64,
                            [l * anno, 0.0, r * anno, run.height as f64 * anno],
                        ));
                    }
                }
            }
        }
        _ => return None,
    }
    Some(
        lines
            .into_iter()
            .filter(|(_, _, [l, _, r, _])| r > l)
            .map(|(origin, rotation, [l, base, r, h])| {
                let (sin_r, cos_r) = rotation.sin_cos();
                let to_world = |x: f64, y: f64| {
                    [
                        origin[0] + x * cos_r - y * sin_r,
                        origin[1] + x * sin_r + y * cos_r,
                    ]
                };
                let (b, t) = (base - FIELD_BOX_BELOW * h, base + FIELD_BOX_ABOVE * h);
                [
                    to_world(l, b),
                    to_world(r, b),
                    to_world(r, t),
                    to_world(l, t),
                ]
            })
            .collect(),
    )
}

fn oriented_mtext_corner_groups(
    verts: &[crate::display::text_vertex::TextVertex],
    text: &document::MText,
    rotation: f64,
    pad: f64,
    annotation_scale: f64,
) -> Vec<[[f64; 2]; 4]> {
    let columns = &text.column_data;
    let count =
        crate::entities::text_support::clamp_mtext_column_count(columns.column_count) as usize;
    if columns.column_type == 0 || count <= 1 || columns.width <= 0.0 {
        return vec![oriented_text_corners(
            verts,
            [text.insertion_point.x, text.insertion_point.y],
            rotation,
            pad,
        )];
    }

    let width = columns.width * annotation_scale;
    let gutter = columns.gutter * annotation_scale;
    let total_width = width * count as f64 + gutter * count.saturating_sub(1) as f64;
    let anchor = match text.attachment_point {
        document::entities::mtext::AttachmentPoint::TopCenter
        | document::entities::mtext::AttachmentPoint::MiddleCenter
        | document::entities::mtext::AttachmentPoint::BottomCenter => 0.5,
        document::entities::mtext::AttachmentPoint::TopRight
        | document::entities::mtext::AttachmentPoint::MiddleRight
        | document::entities::mtext::AttachmentPoint::BottomRight => 1.0,
        _ => 0.0,
    };
    let block_left = -anchor * total_width;
    let origin = [text.insertion_point.x, text.insertion_point.y];
    let (sin_r, cos_r) = rotation.sin_cos();
    let mut bounds = vec![[f64::MAX, f64::MAX, f64::MIN, f64::MIN]; count];
    for vertex in verts {
        let x = vertex.pos[0] as f64 + vertex.pos_low[0] as f64 - origin[0];
        let y = vertex.pos[1] as f64 + vertex.pos_low[1] as f64 - origin[1];
        let local_x = x * cos_r + y * sin_r;
        let local_y = -x * sin_r + y * cos_r;
        let stride = width + gutter;
        let physical = ((local_x - block_left) / stride)
            .floor()
            .clamp(0.0, count.saturating_sub(1) as f64) as usize;
        bounds[physical][0] = bounds[physical][0].min(local_x);
        bounds[physical][1] = bounds[physical][1].min(local_y);
        bounds[physical][2] = bounds[physical][2].max(local_x);
        bounds[physical][3] = bounds[physical][3].max(local_y);
    }
    let to_world = |x: f64, y: f64| {
        [
            origin[0] + x * cos_r - y * sin_r,
            origin[1] + x * sin_r + y * cos_r,
        ]
    };
    bounds
        .into_iter()
        .filter(|bounds| bounds[0] <= bounds[2] && bounds[1] <= bounds[3])
        .map(|bounds| {
            let [left, bottom, right, top] = [
                bounds[0] - pad,
                bounds[1] - pad,
                bounds[2] + pad,
                bounds[3] + pad,
            ];
            [
                to_world(left, bottom),
                to_world(right, bottom),
                to_world(right, top),
                to_world(left, top),
            ]
        })
        .collect()
}

/// How far around its text a frame without a fill stands, as the scale of a
/// background; a fill takes its frame along at its own (measured).
const FRAME_SCALE: f64 = 1.5;

/// The corners of the boxes behind an MTEXT, `covered` by its background, `pad`
/// larger all around.
fn mtext_background_corners(
    text: &document::MText,
    covered: &[[f32; 4]],
    rotation: f64,
    pad: f64,
    annotation_scale: f64,
) -> Vec<[[f64; 2]; 4]> {
    let (sin_r, cos_r) = rotation.sin_cos();
    let corner = |x: f64, y: f64| {
        [
            text.insertion_point.x + x * cos_r - y * sin_r,
            text.insertion_point.y + x * sin_r + y * cos_r,
        ]
    };
    covered
        .iter()
        .map(|covered| covered.map(|side| f64::from(side) * annotation_scale))
        .map(|[left, bottom, right, top]| {
            [
                corner(left - pad, bottom - pad),
                corner(right + pad, bottom - pad),
                corner(right + pad, top + pad),
                corner(left - pad, top + pad),
            ]
        })
        .collect()
}

/// Two triangles for each box, at `elevation`.
fn box_triangles(
    corner_groups: &[[[f64; 2]; 4]],
    elevation: f64,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let mut high = Vec::with_capacity(6 * corner_groups.len());
    let mut low = Vec::with_capacity(6 * corner_groups.len());
    for corners in corner_groups {
        for &k in &[0usize, 1, 2, 0, 2, 3] {
            let (h, l) = split_ds_xyz(corners[k][0], corners[k][1], elevation);
            high.push(h);
            low.push(l);
        }
    }
    (high, low)
}

/// Where the groups of a text stand: scaled by the annotation scale about the
/// text's reference point.
struct TextPlacement {
    ref_origin: [f64; 2],
    anno: f64,
    elevation: f64,
}

impl TextPlacement {
    fn origin(&self, group: &TextStroke) -> [f64; 2] {
        [
            (group.origin[0] - self.ref_origin[0]) * self.anno + self.ref_origin[0],
            (group.origin[1] - self.ref_origin[1]) * self.anno + self.ref_origin[1],
        ]
    }

    fn plane_origin(&self, plane: &TextPlane) -> [f64; 3] {
        std::array::from_fn(|i| {
            plane.scale_origin[i] + (plane.origin[i] - plane.scale_origin[i]) * self.anno
        })
    }

    /// A glyph-local point of `group` in the world.
    fn world(&self, group: &TextStroke, [x, y]: [f32; 2]) -> [f64; 3] {
        let x = x as f64 * self.anno;
        let y = y as f64 * self.anno;
        if let Some(plane) = &group.plane {
            let origin = self.plane_origin(plane);
            std::array::from_fn(|i| origin[i] + plane.x_axis[i] * x + plane.y_axis[i] * y)
        } else {
            let [ox, oy] = self.origin(group);
            [x + ox, y + oy, self.elevation]
        }
    }
}

/// Bins: key = (Some(rgb), bold, filled). Bold strokes bin
/// separately so the editor preview can draw them with a wider
/// pen; filled (TrueType) glyphs bin apart from pen strokes so
/// their outlines skip the entity lineweight (#4111).
struct TextBin {
    color: Option<[f32; 3]>,
    by_layer: bool,
    bold: bool,
    filled: bool,
    pts: Vec<[f32; 3]>,
    pts_low: Vec<[f32; 3]>,
    fill_tris: Vec<[f32; 3]>,
    fill_tris_low: Vec<[f32; 3]>,
}

/// The bin of that key, made when there is none yet.
fn find_or_make(
    bins: &mut Vec<TextBin>,
    color: Option<[f32; 3]>,
    by_layer: bool,
    bold: bool,
    filled: bool,
) -> &mut TextBin {
    let at = bins
        .iter()
        .position(|b| {
            b.color == color && b.by_layer == by_layer && b.bold == bold && b.filled == filled
        })
        .unwrap_or_else(|| {
            bins.push(TextBin {
                color,
                by_layer,
                bold,
                filled,
                pts: Vec::new(),
                pts_low: Vec::new(),
                fill_tris: Vec::new(),
                fill_tris_low: Vec::new(),
            });
            bins.len() - 1
        });
    &mut bins[at]
}

/// The glyph quads of a text, and its searchable runs.
#[derive(Default)]
struct TextGlyphs {
    verts: Vec<TextVertex>,
    by_layer: Vec<std::ops::Range<usize>>,
    searchable: Vec<SearchableTextRun>,
}

impl TextGlyphs {
    /// The pick box, from the rendered glyph quads.
    fn aabb(&self) -> [f32; 4] {
        if self.verts.is_empty() {
            return WireModel::UNBOUNDED_AABB;
        }
        let (mut nx, mut ny, mut xx, mut xy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for v in &self.verts {
            let x = v.pos[0] as f64 + v.pos_low[0] as f64;
            let y = v.pos[1] as f64 + v.pos_low[1] as f64;
            nx = nx.min(x);
            xx = xx.max(x);
            ny = ny.min(y);
            xy = xy.max(y);
        }
        [nx as f32, ny as f32, xx as f32, xy as f32]
    }
}

/// The turn of the first glyph run, else that of the text itself.
fn drawn_rotation(stroke_groups: &[TextStroke], text: &document::MText) -> f64 {
    stroke_groups
        .iter()
        .find_map(|group| group.run().map(|run| run.rotation as f64))
        .unwrap_or(text.rotation)
}

impl EntityWires<'_> {
    /// Strokes are pre-grouped by world origin (one TextStroke per
    /// line / per run / per fragment), each carrying an optional
    /// colour override produced by MTEXT inline `\C` / `\c`. We bin
    /// groups by override colour and emit one WireModel per bin so a
    /// single MTEXT can hand back N colour-distinct wires when the
    /// value mixes inline colours. `covered` are the boxes an MTEXT's
    /// background stands behind.
    pub(super) fn text_wires(
        &self,
        stroke_groups: Vec<TextStroke>,
        mut snaps: Snaps,
        covered: &[[f32; 4]],
    ) -> Vec<WireModel> {
        let place = TextPlacement {
            // Scale MTEXT around its attachment point.
            ref_origin: match self.entity {
                EntityType::MText(m) => [m.insertion_point.x, m.insertion_point.y],
                _ => stroke_groups
                    .first()
                    .map(|g| g.origin)
                    .unwrap_or([0.0, 0.0]),
            },
            anno: self.anno_scale as f64,
            elevation: entity_z(self.entity) as f64,
        };
        let bins = self.stroke_bins(&stroke_groups, &place);
        let glyphs = self.text_glyphs(&stroke_groups, &place);
        let text_aabb = glyphs.aabb();

        let mut out: Vec<WireModel> = Vec::new();
        out.extend(self.field_background(&stroke_groups, &place, &glyphs.verts, text_aabb));
        // Text with run-less strokes (underline, a fraction rule) takes the
        // stroke route below, and its mask and frame must not be lost there.
        if text_aabb != WireModel::UNBOUNDED_AABB {
            out.extend(self.mtext_chrome(&stroke_groups, &place, covered));
        }
        // Empty input (no glyphs) → emit a single empty wire so the
        // entity still has a hit-test target via snap_pts. With SDF on
        // this is the normal path (strokes suppressed) and the wire
        // also carries the glyph quads built above.
        if bins.is_empty() {
            // Debug (env OCS_TEXT_BOX): draw a rectangle around the glyph
            // bounds as a separate outline wire so the text box is
            // visible for testing. The empty text wire below is left
            // untouched (still the SDF + pick target).
            if !glyphs.verts.is_empty() && crate::text::sdf_atlas::text_box_debug() {
                out.push(self.text_box_outline(text_aabb, place.elevation));
            }
            out.push(WireModel {
                // Glyphs adapted against the text's own fill colour
                // keep it under any background: say so, or the view
                // would swap them against the canvas.
                bg_adapt: explicit_mtext_background(self.entity).map(|fill| {
                    Box::new(BgAdaptInputs {
                        raw_color: self.color,
                        contrast_bg: Some(fill),
                        ..Default::default()
                    })
                }),
                aabb: text_aabb,
                ..self.wire(WireGeom {
                    key_vertices: snaps.key_vertices,
                    extras: WireExtras {
                        snap_pts: snaps.snap_pts,
                        tangent_geoms: snaps.tangent_geoms,
                        text_verts: glyphs.verts,
                        text_by_layer: glyphs.by_layer,
                        searchable_text: glyphs.searchable,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                })
            });
            return out;
        }

        for bin in bins {
            self.push_bin_wires(bin, &mut snaps, &mut out);
        }

        // Composite Text objects (e.g. a tolerance frame) keep geometry
        // in `bins` (run-less groups) and text in `glyphs` (run
        // groups). Emit the glyphs on their own wire carrying the tight
        // glyph-box AABB so the text draws + picks alongside the box
        // strokes. TEXT / MTEXT never reach here with SDF on (their bins
        // are empty → the early-return path above).
        if !glyphs.verts.is_empty() {
            out.push(WireModel {
                aabb: text_aabb,
                ..self.wire(WireGeom {
                    extras: WireExtras {
                        text_verts: glyphs.verts,
                        text_by_layer: glyphs.by_layer,
                        searchable_text: glyphs.searchable,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                })
            });
        }

        if out.is_empty() {
            out.push(self.snap_wire(snaps));
        }
        out
    }

    /// The outlines and fills of the groups drawn as vectors.
    fn stroke_bins(&self, stroke_groups: &[TextStroke], place: &TextPlacement) -> Vec<TextBin> {
        // Selection forces a single uniform colour — never split.
        let split_by_color = !self.selected;
        let mut bins: Vec<TextBin> = Vec::new();
        // Run groups normally render as textured quads. Web runs that
        // require bidi or joined-script shaping keep their already
        // shaped vector geometry because the per-glyph SDF path has no
        // cluster-position data.
        for group in stroke_groups.iter().filter(|group| {
            self.force_text_strokes
                || group.run().is_none()
                || group
                    .run()
                    .is_some_and(|run| crate::text::web_font::requires_shaping(&run.text))
        }) {
            let (strokes, fill_tris) = group.outlines();
            let bin = find_or_make(
                &mut bins,
                if split_by_color { group.color } else { None },
                split_by_color && group.by_layer,
                group.run().is_some_and(|r| r.bold),
                !fill_tris.is_empty(),
            );

            // 1. Process outline strokes
            for stroke in strokes.iter() {
                if stroke.len() < 2 {
                    continue;
                }
                if !bin.pts.is_empty() {
                    bin.pts.push([f32::NAN, f32::NAN, f32::NAN]);
                    bin.pts_low.push([0.0; 3]);
                }
                for &point in stroke {
                    let [x, y, z] = place.world(group, point);
                    let (h, l) = split_ds_xyz(x, y, z);
                    bin.pts.push(h);
                    bin.pts_low.push(l);
                }
            }

            // 2. Process fill triangles
            for &point in fill_tris.iter() {
                let [x, y, z] = place.world(group, point);
                let (h, l) = split_ds_xyz(x, y, z);
                bin.fill_tris.push(h);
                bin.fill_tris_low.push(l);
            }
        }
        bins
    }

    /// Build each run's glyph quads here and carry them on the wire.
    /// They ride with the wire through the tess memo, hit-
    /// materialisation and (for block content) the block-expand
    /// transform — no separate document-wide collector.
    fn text_glyphs(&self, stroke_groups: &[TextStroke], place: &TextPlacement) -> TextGlyphs {
        let anno = place.anno;
        let mut glyphs = TextGlyphs::default();
        // Selection tints the whole run; otherwise inline `\C`
        // colours (bin key) win, falling back to entity colour.
        for group in stroke_groups {
            let Some(run) = group.run() else { continue };
            if crate::text::web_font::requires_shaping(&run.text) {
                continue;
            }
            // Searchable counterpart, cleaned once here and
            // pushed after layout below (one run per laid-out
            // group, so MTEXT wrap/attachment and rotation are
            // already baked into the origin — no re-layout).
            let visible = clean_searchable_text(&run.text);
            let [ox, oy] = place.origin(group);
            // Base colour only (inline `\C` wins). Selection /
            // hover recolouring is done by the text-highlight
            // overlay, so the base glyphs stay neutral — else a
            // deselect would leave stale-tinted glyphs until the
            // next geometry rebuild (the base text buffer only
            // rebuilds on geometry, not on a pick).
            let gcolor = group
                .color
                .map(|c| [c[0], c[1], c[2], self.entity_color[3]])
                .unwrap_or(self.entity_color);
            let gcolor = crate::scene::view::render::adapt_to_bg(
                gcolor,
                text_contrast_background(self.entity, self.bg_color),
            );
            let (quads, pen_adv) =
                crate::text::glyph_quads::layout_glyph_quads_shared(
                    run.height,
                    run.rotation,
                    run.width_factor,
                    run.oblique,
                    run.tracking,
                    &run.font,
                    run.bold,
                    &run.text,
                );
            let first_vertex = glyphs.verts.len();
            if let Some(plane) = &group.plane {
                crate::scene::pipeline::text_gpu::push_glyph_vertices_on_plane(
                    &mut glyphs.verts,
                    &quads,
                    place.plane_origin(plane),
                    plane.x_axis,
                    plane.y_axis,
                    anno,
                    gcolor,
                    0.0,
                );
            } else {
                crate::display::text_vertex::push_glyph_vertices(
                    &mut glyphs.verts,
                    &quads,
                    [ox, oy, place.elevation],
                    anno,
                    gcolor,
                    0.0,
                );
            }
            if group.by_layer && glyphs.verts.len() > first_vertex {
                glyphs.by_layer.push(first_vertex..glyphs.verts.len());
            }
            // Searchable run: same adapted colour as the quads,
            // exact pen advance in world units (layout's final
            // pen position × annotation factor, like the quads).
            if !visible.is_empty() {
                let advance = crate::text::glyph_quads::written_advance(run, &visible, pen_adv);
                let mut written = SearchableTextRun {
                    text: visible,
                    height: (f64::from(run.height) * anno) as f32,
                    rotation: run.rotation,
                    color: gcolor,
                    bold: run.bold,
                    font: run.font.clone(),
                    adv_width: (f64::from(advance) * anno) as f32,
                    shear: run.oblique.tan(),
                    ..Default::default()
                };
                match &group.plane {
                    // Laid out about the plane's origin, then
                    // stood where the plane is.
                    Some(plane) => {
                        let origin = place.plane_origin(plane);
                        crate::display::wire_model::map_searchable_runs(
                            std::slice::from_mut(&mut written),
                            &|p| {
                                std::array::from_fn(|i| {
                                    origin[i] + plane.x_axis[i] * p[0] + plane.y_axis[i] * p[1]
                                })
                            },
                        );
                    }
                    None => written.origin = [ox, oy, place.elevation],
                }
                glyphs.searchable.push(written);
            }
        }
        glyphs
    }

    /// FIELDDISPLAY: a field shows on a gray box behind its glyphs,
    /// on screen only — for SDF glyphs and shaped stroke text alike.
    fn field_background(
        &self,
        stroke_groups: &[TextStroke],
        place: &TextPlacement,
        verts: &[TextVertex],
        text_aabb: [f32; 4],
    ) -> Option<WireModel> {
        let (document, entity) = (self.document, self.entity);
        if !self.display_options.field_display
            || !crate::entities::field::hosts_field(document, entity)
        {
            return None;
        }
        let runs =
            field_run_corner_groups(document, entity, stroke_groups, place.anno, place.ref_origin);
        let corner_groups = match entity {
            _ if runs.is_some() => runs.unwrap_or_default(),
            _ if text_aabb == WireModel::UNBOUNDED_AABB => Vec::new(),
            EntityType::MText(m) => {
                let drawn = crate::entities::mtext::with_drawn_columns(m, document);
                oriented_mtext_corner_groups(
                    verts,
                    drawn.as_ref().unwrap_or(m),
                    drawn_rotation(stroke_groups, m),
                    0.0,
                    place.anno,
                )
            }
            EntityType::Text(t) => vec![oriented_text_corners(
                verts,
                [t.insertion_point.x, t.insertion_point.y],
                t.rotation,
                0.0,
            )],
            EntityType::AttributeEntity(a) => vec![oriented_text_corners(
                verts,
                [a.insertion_point.x, a.insertion_point.y],
                a.rotation,
                0.0,
            )],
            _ => Vec::new(),
        };
        let (fill_tris, fill_tris_low) = box_triangles(&corner_groups, place.elevation);
        if fill_tris.is_empty() {
            return None;
        }
        Some(WireModel {
            plot_visible: false,
            color: crate::entities::field::BACKGROUND,
            ..self.wire(WireGeom {
                extras: WireExtras {
                    fill_tris,
                    fill_tris_low,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            })
        })
    }

    /// MTEXT background mask and frame follow the box of the text.
    fn mtext_chrome(
        &self,
        stroke_groups: &[TextStroke],
        place: &TextPlacement,
        covered: &[[f32; 4]],
    ) -> Vec<WireModel> {
        let mut wires: Vec<WireModel> = Vec::new();
        let EntityType::MText(m) = self.entity else {
            return wires;
        };
        // Bit 0 turns the fill on; bit 1 only says that
        // it takes the window's colour, and a text keeps
        // that choice with its mask turned off (2).
        let has_fill = m.background_fill_flags & 0x01 != 0;
        let has_frame = m.background_fill_flags & 0x10 != 0;
        if !has_fill && !has_frame {
            return wires;
        }
        let text_height = m.height * place.anno;
        let scale = if has_fill {
            m.background_scale
        } else {
            FRAME_SCALE
        };
        let pad = (scale - 1.0).max(0.0) * text_height;
        let corner_groups = mtext_background_corners(
            m,
            covered,
            drawn_rotation(stroke_groups, m),
            pad,
            place.anno,
        );
        // Fill / mask — two triangles behind the glyphs.
        if has_fill {
            let mut fill_color = if m.background_fill_flags & 0x02 != 0 {
                self.bg_color
            } else {
                color_or_inherit(&m.background_color, self.bg_color)
            };
            // Group 441: the mask's own transparency,
            // as a leader's background fill does.
            fill_color[3] *= mtext_background_opacity(m.background_transparency);
            let (fill_tris, fill_tris_low) = box_triangles(&corner_groups, place.elevation);
            wires.push(WireModel {
                bg_adapt: (m.background_fill_flags & 0x02 != 0).then(|| {
                    Box::new(BgAdaptInputs {
                        raw_color: fill_color,
                        canvas_color: true,
                        preserve_color: true,
                        ..Default::default()
                    })
                }),
                color: fill_color,
                ..self.wire(WireGeom {
                    extras: WireExtras {
                        fill_tris,
                        fill_tris_low,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                })
            });
        }
        // Text frame — a closed rectangle in the text
        // colour around the same box.
        if has_frame {
            let mut fp = Vec::with_capacity(6 * corner_groups.len());
            let mut fpl = Vec::with_capacity(6 * corner_groups.len());
            for (group_index, corners) in corner_groups.iter().enumerate() {
                if group_index > 0 {
                    fp.push([f32::NAN; 3]);
                    fpl.push([0.0; 3]);
                }
                for &[x, y] in &[corners[0], corners[1], corners[2], corners[3], corners[0]] {
                    let (h, lo) = split_ds_xyz(x, y, place.elevation);
                    fp.push(h);
                    fpl.push(lo);
                }
            }
            wires.push(WireModel {
                color: self.entity_color,
                ..self.wire(WireGeom {
                    points: fp.into(),
                    points_low: fpl.into(),
                    ..Default::default()
                })
            });
        }
        wires
    }

    fn text_box_outline(&self, text_aabb: [f32; 4], elevation: f64) -> WireModel {
        let [nx, ny, xx, xy] = text_aabb.map(f64::from);
        let mut pts = Vec::with_capacity(5);
        let mut low = Vec::with_capacity(5);
        for (x, y) in [(nx, ny), (xx, ny), (xx, xy), (nx, xy), (nx, ny)] {
            let (hh, ll) = split_ds_xyz(x, y, elevation);
            pts.push(hh);
            low.push(ll);
        }
        WireModel {
            color: [1.0, 0.0, 1.0, 1.0],
            ..self.wire(WireGeom {
                points: pts.into(),
                points_low: low.into(),
                ..Default::default()
            })
        }
    }

    /// The strokes of a bin, then its fills; the first wire takes `snaps`.
    fn push_bin_wires(&self, bin: TextBin, snaps: &mut Snaps, out: &mut Vec<WireModel>) {
        let wire_color = match bin.color {
            Some([r, g, b]) => [r, g, b, self.color[3]],
            None => self.color,
        };
            // Bold text strokes carry a wider pen so the editor preview
            // draws them thicker (these stroke wires exist only when
            // strokes are forced, i.e. the preview; the main render uses
            // SDF where bold is a wider baked pen).
            // A filled glyph's outline only smooths the fill's edge;
            // TrueType text takes no lineweight, so it stays a hairline.
            let bin_lw = if bin.filled {
                0.0
            } else if bin.bold {
                self.line_weight_px.max(1.0) * 2.4
            } else {
                self.line_weight_px
            };

        if !bin.pts.is_empty() {
            let Snaps {
                snap_pts,
                key_vertices,
                tangent_geoms,
            } = std::mem::take(snaps);
            out.push(WireModel {
                color: wire_color,
                line_weight_px: bin_lw,
                ..self.wire(WireGeom {
                    points: bin.pts.into(),
                    points_low: bin.pts_low.into(),
                    key_vertices,
                    extras: WireExtras {
                        snap_pts,
                        tangent_geoms,
                        strokes_by_layer: bin.by_layer,
                        ..Default::default()
                    }
                    .into_optional(),
                })
            });
        }

        if !bin.fill_tris.is_empty() {
            let Snaps {
                snap_pts,
                key_vertices,
                tangent_geoms,
            } = std::mem::take(snaps);
            out.push(WireModel {
                color: wire_color,
                ..self.wire(WireGeom {
                    key_vertices,
                    extras: WireExtras {
                        snap_pts,
                        tangent_geoms,
                        strokes_by_layer: bin.by_layer,
                        fill_tris: bin.fill_tris,
                        fill_tris_low: bin.fill_tris_low,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                })
            });
        }
    }
}
