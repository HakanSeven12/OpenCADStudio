//! The wires of one entity: each kind that draws more than its own path in a
//! part of its own, everything else in `plain_wires`.

use super::*;

/// Paper-space linetype scaling belongs to the viewport uniform. Keeping
/// resident geometry at its model-space scale prevents every MSPACE wheel
/// tick from rebuilding and uploading the viewport's complete wire set.
const PSLT_FACTOR: f32 = 1.0;

/// One entity and the view it is drawn for.
#[derive(Clone, Copy)]
struct EntityTess<'a> {
    document: &'a document::Document,
    selected: &'a HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    /// A linetype follows the annotation scale whether or not its object is
    /// annotative, so this is the scale as it came in.
    linetype_anno: f32,
    annotation_scale_handle: Option<Handle>,
    e: &'a EntityType,
    h: Handle,
    sel: bool,
    block_cache: Option<&'a cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<&'a crate::scene::viewport_walk::ViewportLt>,
    reference_only: &'a HashSet<Handle>,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tessellate_entity_inner(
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
    // Per-object annotation contexts store each representation relative to the
    // native/default scale. Resolve that ratio once before TEXT/MTEXT,
    // DIMENSION, and MULTILEADER reach their independent tessellation paths.
    let effective_anno_scale = if matches!(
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

    let entity = EntityTess {
        document,
        selected,
        active_viewport,
        bg_color,
        anno_scale: effective_anno_scale,
        linetype_anno: anno_scale,
        annotation_scale_handle,
        e,
        h,
        sel,
        block_cache,
        view_aabb,
        world_per_pixel,
        viewport_lt,
        reference_only,
        display_options,
    };
    if let Some(wires) = entity.culled() {
        return wires;
    }
    if let EntityType::Viewport(vp) = e {
        return entity.viewport_border(vp);
    }
    let look = entity.look();
    if let Some(wires) = entity.multi_view_block() {
        return wires;
    }

    // ── Proxy / application object: draw its cached preview ──────────────────
    if let Some(wires) = proxy_wires(
        document,
        e,
        look,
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

    match e {
        // ── Section symbol (AcDbSectionSymbol): draw the "A-A" cut mark ──────────
        //
        // The DWG reader decodes the two cut-line endpoints, the signed end ticks
        // and the identifier. Synthesize the end ticks + arrowheads + label glyphs
        // so the mark is visible on the layout. The raw
        // record is still preserved for lossless write-back.
        EntityType::SectionSymbol(s) => section_symbol_wires(
            document,
            s,
            document.section_view_style.as_ref(),
            h,
            look.color,
            sel,
            look.line_weight_px,
        ),
        EntityType::ViewBorder(b) => view_border_wires(b, h, sel),
        EntityType::Dimension(dim) => entity
            .dimension_picture()
            .unwrap_or_else(|| entity.dimension(dim, look)),
        EntityType::MultiLeader(ml) => entity.multileader(ml, look),
        EntityType::Table(table) => entity
            .table_picture(table)
            .or_else(|| entity.table_cells(table, look))
            .unwrap_or_else(|| entity.plain_wires(look)),
        EntityType::Insert(ins) => entity.insert(ins, look),
        _ => entity.plain_wires(look),
    }
}

/// Drawing-view borders are non-plotting aids: nothing is drawn normally,
/// but the view must still be click-selectable anywhere inside its
/// rectangle — emit an invisible pick-only wire carrying the border rect as
/// its interior pick surface. When selected, the rect outline is drawn so
/// the selection has visible feedback.
fn view_border_wires(b: &document::entities::ViewBorder, h: Handle, sel: bool) -> Vec<WireModel> {
    let (x0, y0) = (b.min[0], b.min[1]);
    let (x1, y1) = (b.max[0], b.max[1]);
    if !(x1 > x0 && y1 > y0) {
        return vec![];
    }
    let (pick_tris, pick_tris_low) =
        convert::tessellate::points_to_ds(crate::entities::common::quad_pick_tris(&[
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
    vec![WireModel {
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
    }]
}

impl EntityTess<'_> {
    /// The ratio complex linetypes are walked at.
    fn complex_lt_anno(&self) -> f32 {
        complex_linetype_anno(
            self.document,
            self.linetype_anno,
            self.viewport_lt.map(|lt| lt.factor),
        )
    }

    fn lt_scale(&self) -> f32 {
        self.document.header.linetype_scale as f32 * self.e.common().linetype_scale as f32
    }

    /// What the entity itself draws in: its style against the background and
    /// the lock of its layer.
    fn look(&self) -> ProxyInherit {
        let Self {
            document,
            active_viewport,
            bg_color,
            e,
            display_options,
            ..
        } = *self;
        let (entity_color, pattern_length, pattern, line_weight_px, aci) =
            view::render::render_style_for_viewport(document, e, active_viewport);
        let contrast_bg = convert::tessellate::text_contrast_background(e, bg_color);
        let entity_color = view::render::adapt_to_bg(entity_color, contrast_bg);
        let entity_color = fade_if_locked(document, e, entity_color, bg_color, display_options);
        ProxyInherit {
            color: entity_color,
            aci,
            pattern_length,
            pattern,
            line_weight_px,
        }
    }

    /// Expand `insert` for this entity and view, complex linetypes included.
    fn expand(
        &self,
        insert: &document::entities::Insert,
        options: BlockObjectOptions,
    ) -> ExpandedBlockObject {
        expand_block_object(
            self.document,
            insert,
            self.h,
            self.sel,
            self.active_viewport,
            self.bg_color,
            self.anno_scale,
            self.annotation_scale_handle,
            self.block_cache,
            self.view_aabb,
            self.world_per_pixel,
            PSLT_FACTOR,
            BlockObjectOptions {
                complex_lt_anno: Some(self.complex_lt_anno()),
                ..options
            },
            self.display_options,
        )
    }

    fn attribute_wires(
        &self,
        wires: &mut Vec<WireModel>,
        insert: &document::entities::Insert,
        style: BlockObjectStyle,
        is_xref: bool,
    ) {
        crate::scene::convert::insert_tess::append_insert_attribute_wires(
            wires,
            self.document,
            insert,
            self.h,
            &crate::scene::cache::block_cache::InsertDraw {
                selected: self.sel,
                pslt_factor: PSLT_FACTOR,
                is_xref,
                anno_scale: self.anno_scale,
                display_options: self.display_options,
                ..crate::scene::cache::block_cache::InsertDraw::new(style, self.bg_color)
            },
            self.annotation_scale_handle,
        );
    }

    /// Frustum + LOD cull for non-Insert, non-Viewport entities. Insert is
    /// handled separately (its WCS bbox depends on the block defn AABB ×
    /// Insert transform — done inside expand_insert). Viewports always emit
    /// so the viewport frame stays visible regardless of zoom.
    ///
    /// `Some` is what is drawn instead of the whole entity.
    fn culled(&self) -> Option<Vec<WireModel>> {
        let Self {
            document,
            active_viewport,
            bg_color,
            e,
            h,
            sel,
            view_aabb,
            world_per_pixel,
            display_options,
            ..
        } = *self;
        let needs_cull = view_aabb.is_some() || world_per_pixel.is_some();
        if needs_cull {
            match e {
                EntityType::Viewport(_) | EntityType::Insert(_) => {}
                _ => {
                    let ab = entity_aabb_in(document, e);
                    if ab != WireModel::UNBOUNDED_AABB {
                        if let Some(view) = view_aabb {
                            if cache::block_cache::aabb_disjoint_xy(ab, view) {
                                return Some(Vec::new());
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
                                    return Some(vec![lod_stub_wire_3d(
                                        h.value().to_string(),
                                        entity_color,
                                        sel,
                                        aci_idx,
                                        ab,
                                        z_min,
                                        z_max,
                                    )]);
                                }
                                return Some(vec![lod_stub_wire(
                                    h.value().to_string(),
                                    entity_color,
                                    sel,
                                    aci_idx,
                                    ab,
                                    0.0,
                                    0.0,
                                )]);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn viewport_border(&self, vp: &document::entities::Viewport) -> Vec<WireModel> {
        let Self {
            document,
            active_viewport,
            bg_color,
            annotation_scale_handle,
            e,
            h,
            sel,
            world_per_pixel,
            display_options,
            ..
        } = *self;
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
            convert::tessellate::WireDraw {
                selected: sel,
                color,
                pattern_length,
                pattern,
                line_weight_px,
                anno_scale: 1.0,
                annotation_scale_handle,
                world_per_pixel,
                bg_color,
                force_text_strokes: false,
                display_options,
            },
        );
        let ab = entity_aabb_in(document, e);
        for w in &mut wires {
            if !is_active {
                w.aci = aci;
            }
            set_wire_aabb(w, ab);
        }
        wires
    }

    /// A multi-view block reference draws the block of its view from above,
    /// and the texts of a tag.
    fn multi_view_block(&self) -> Option<Vec<WireModel>> {
        let Self {
            document,
            e,
            anno_scale,
            ..
        } = *self;
        if !matches!(e, EntityType::Extended(_)) {
            return None;
        }
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .next()
        {
            let expanded = self.expand(
                &block_use.insert,
                BlockObjectOptions {
                    scale_policy: block_use.scale_policy,
                    ..BlockObjectOptions::default()
                },
            );
            let style = expanded.style;
            let mut wires = expanded.wires;
            self.attribute_wires(&mut wires, &block_use.insert, style, expanded.is_xref);
            return Some(wires);
        }
        None
    }

    /// Render non-annotative dimensions from their stored picture block.
    /// Rebuild geometry only when no usable block exists. An empty expansion
    /// can mean every picture member is on an off layer, so it must not fall
    /// through to synthesized geometry; a picture of nothing but definition
    /// points is not usable.
    fn dimension_picture(&self) -> Option<Vec<WireModel>> {
        let Self {
            document,
            e,
            anno_scale,
            ..
        } = *self;
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .find(|block_use| block_use.active)
        {
            let mut wires = self.expand(
                &block_use.insert,
                BlockObjectOptions {
                    suppress_root_points: block_use.suppress_root_points,
                    scale_policy: block_use.scale_policy,
                    ..BlockObjectOptions::default()
                },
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
                return Some(wires);
            }
        }
        None
    }

    fn dimension(&self, dim: &document::entities::Dimension, look: ProxyInherit) -> Vec<WireModel> {
        let Self {
            document,
            selected,
            active_viewport,
            bg_color,
            anno_scale,
            e,
            h,
            sel,
            view_aabb,
            world_per_pixel,
            reference_only,
            display_options,
            ..
        } = *self;
        let aabb = entity_aabb_in(document, e);
        use crate::scene::convert::dimension_tess::DimensionTess;
        let mut wires = dim.tessellate(
            document,
            h,
            sel,
            look.color,
            look.line_weight_px,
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
            set_wire_pen(document, e, w, look.aci, bg_color, display_options);
            // The whole-dimension box is a broad-phase hint for stroke/fill
            // wires (picked by proximity). An empty SDF-text wire instead
            // keeps its own tight glyph-box AABB so the text pick box hugs the
            // text — clicking empty space inside the dimension selects nothing,
            // only the lines or the text do.
            if !w.points.is_empty() || !w.fill_tris.is_empty() {
                set_wire_aabb(w, aabb);
            }
        }
        wires
    }

    fn multileader(
        &self,
        ml: &document::entities::MultiLeader,
        look: ProxyInherit,
    ) -> Vec<WireModel> {
        let Self {
            document,
            active_viewport,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            e,
            h,
            sel,
            block_cache,
            view_aabb,
            world_per_pixel,
            display_options,
            ..
        } = *self;
        let aabb = entity_aabb_in(document, e);
        use crate::scene::convert::multileader_tess::MultiLeaderTess;
        let mut wires = ml.tessellate(
            document,
            h,
            crate::scene::convert::tessellate::WireDraw {
                selected: sel,
                color: look.color,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: look.line_weight_px,
                anno_scale,
                annotation_scale_handle,
                world_per_pixel,
                bg_color,
                force_text_strokes: false,
                display_options,
            },
            crate::scene::convert::multileader_tess::LeaderSite {
                active_viewport,
                block_cache,
                view_aabb,
                complex_lt_anno: self.complex_lt_anno(),
            },
        );
        for w in &mut wires {
            set_wire_pen(document, e, w, look.aci, bg_color, display_options);
            // As with dimensions: keep the whole-leader box only on stroke/fill
            // wires; empty SDF-text wires keep their tight glyph-box AABB.
            if !w.points.is_empty() || !w.fill_tris.is_empty() {
                set_wire_aabb(w, aabb);
            }
        }
        wires
    }

    /// Table baked-block fast path.
    ///
    /// A table may store final rendered geometry (cell text, gridlines,
    /// fill) into a per-instance block (usually `*T###`) referenced through
    /// `table.block_record_handle`. The block's text uses the *displayed*
    /// height; synthesising cells from `self.rows + TableStyle` instead would
    /// re-apply the table's scale factor on top of already-baked geometry.
    /// When the block exists we render it directly. Same pattern as
    /// Dimension's `block_name`.
    fn table_picture(&self, table: &document::entities::Table) -> Option<Vec<WireModel>> {
        let Self {
            document,
            e,
            anno_scale,
            ..
        } = *self;
        if let Some(block_use) =
            crate::scene::render_graph::entity_render_block_uses(document, e, anno_scale)
                .into_iter()
                .find(|block_use| {
                    block_use.active
                        && block_use.role == crate::scene::render_graph::BlockRole::TablePicture
                })
        {
            let mut wires = self.expand(
                &block_use.insert,
                BlockObjectOptions {
                    scale_policy: block_use.scale_policy,
                    ..BlockObjectOptions::default()
                },
            )
            .wires;
            if !wires.is_empty() {
                convert::table_picture_snaps::snap_to_borders(&mut wires, table);
                let aabb = entity_aabb_in(document, e);
                for wire in &mut wires {
                    if !wire.points.is_empty() || !wire.fill_tris.is_empty() {
                        set_wire_aabb(wire, aabb);
                    }
                }
                return Some(wires);
            }
        }
        None
    }

    /// A table without a picture, drawn from its cells.
    fn table_cells(
        &self,
        table: &document::entities::Table,
        look: ProxyInherit,
    ) -> Option<Vec<WireModel>> {
        let Self {
            document,
            e,
            sel,
            display_options,
            ..
        } = *self;
        let table_anno = 1.0;
        let mut wires = crate::entities::table::tessellate_table(
            table,
            document,
            sel,
            look.color,
            look.line_weight_px,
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
                Self {
                    anno_scale: table_anno,
                    annotation_scale_handle: None,
                    ..*self
                }
                .expand(
                    &block_use.insert,
                    BlockObjectOptions {
                        scale_policy: block_use.scale_policy,
                        ..BlockObjectOptions::default()
                    },
                )
                .wires,
            );
        }
        (!wires.is_empty()).then(|| {
            let aabb = entity_aabb_in(document, e);
            for wire in &mut wires {
                wire.aci = look.aci;
                if !wire.points.is_empty() || !wire.fill_tris.is_empty() {
                    set_wire_aabb(wire, aabb);
                }
            }
            wires
        })
    }

    fn insert(&self, ins: &document::entities::Insert, look: ProxyInherit) -> Vec<WireModel> {
        let Self {
            h,
            sel,
            block_cache,
            ..
        } = *self;
        // `insert_point` is in the OCS of `normal`.
        let w = document::types::Matrix3::arbitrary_axis(ins.normal) * ins.insert_point;
        let ip = glam::DVec3::new(w.x, w.y, w.z);
        let marker = WireModel {
            name: crate::display::wire_model::WireName::from_handle(h),
            color: look.color,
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

        let expanded = self.expand(
            ins,
            BlockObjectOptions {
                apply_xclip: true,
                ..BlockObjectOptions::default()
            },
        );
        let style = expanded.style;
        let is_xref = expanded.is_xref;
        let mut wires = expanded.wires;

        if block_cache.is_some_and(|cache| cache.nested_attributes(h, ins)) {
            // These have already been drawn in the parent's original frame.
            wires.push(marker);
            return wires;
        }
        self.attribute_wires(&mut wires, ins, style, is_xref);
        wires.push(marker);
        wires
    }

    /// Every other entity: its own path, in its linetype.
    fn plain_wires(&self, look: ProxyInherit) -> Vec<WireModel> {
        let Self {
            document,
            active_viewport,
            e,
            sel,
            ..
        } = *self;
        let aabb = entity_aabb_in(document, e);
        let mut bases = self.base_wires(look, aabb);
        if let (EntityType::MLine(mline), false) = (e, sel) {
            self.style_mline_elements(mline, &mut bases);
        }
        if let EntityType::Underlay(underlay) = e {
            bases.extend(self.underlay_content(underlay, look.color));
        }
        if let EntityType::MLine(mline) = e {
            self.walk_mline(mline, &mut bases, aabb);
        }

        // A hidden mask frame remains selectable and appears while selected, but
        // contributes no visible line work during normal display. The interior
        // pick triangles remain intact.
        // Complex linetypes (with embedded shapes / text) expand the entity's
        // path along its tangent. A polyline with arc segments tessellates to one
        // wire per arc plus one wire of its straight segments, so it walks its own
        // ordered path (`polyline_lt_path`); every other entity is one wire.
        // A hatch has only hidden strokes for the snaps, and no path to walk.
        let lt_name = view::render::linetype_name_for_viewport(document, e, active_viewport);
        let own_complex = (!matches!(e, EntityType::MLine(_) | EntityType::Hatch(_)))
            .then(|| crate::catalog::linetypes::resolve_complex_lt(document, lt_name))
            .flatten();
        if let Some(clt) = own_complex {
            if let Some(wires) = self.walked_linetype(&clt, &mut bases, look, aabb) {
                return wires;
            }
        }
        self.dgn_line_style(lt_name, &mut bases, look, aabb);
        bases
    }

    /// The path of the entity as the viewport shows it, its linetype plain.
    fn base_wires(&self, look: ProxyInherit, aabb: [f32; 4]) -> Vec<WireModel> {
        let Self {
            document,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            e,
            h,
            sel,
            world_per_pixel,
            display_options,
            ..
        } = *self;
        let ProxyInherit {
            color: entity_color,
            aci,
            pattern_length,
            pattern,
            line_weight_px,
        } = look;
        // TEXT / MTEXT / ATTDEF / ATTRIB / Tolerance all render as SDF glyph quads
        // (crisp at every zoom), so there is no text LOD ladder — they fall through
        // to the full tessellation path below.

        let mut bases = convert::tessellate::tessellate(
            document,
            h,
            e,
            convert::tessellate::WireDraw {
                selected: sel,
                color: entity_color,
                pattern_length,
                pattern,
                line_weight_px,
                anno_scale,
                annotation_scale_handle,
                world_per_pixel,
                bg_color,
                force_text_strokes: false,
                display_options,
            },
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
        bases
    }

    /// An MLINE element draws in this viewport as the line it explodes to, on
    /// the background and locked layer the entity's own colour adapts to.
    fn style_mline_elements(
        &self,
        mline: &document::entities::MLine,
        bases: &mut [WireModel],
    ) {
        let Self {
            document,
            active_viewport,
            bg_color,
            e,
            display_options,
            ..
        } = *self;
        for b in bases {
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

    /// PDF underlay geometry: hidden, unplotted wires that object snaps
    /// (nearest, intersection, perpendicular, centre) find, beside the page
    /// frame — one per segment or circle, so they intersect each other.
    fn underlay_content(
        &self,
        underlay: &document::entities::Underlay,
        color: [f32; 4],
    ) -> Vec<WireModel> {
        let Self {
            document,
            bg_color,
            h,
            sel,
            ..
        } = *self;
        let mut wires = Vec::new();
        for piece in crate::scene::model::pdf_vector::underlay_snap_geometry(underlay, document) {
            let (points, points_low) = convert::tessellate::points_to_ds(piece.points);
            let mut wire = WireModel::solid(h.value().to_string(), points, color, sel);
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
            wires.push(wire);
        }
        // DWF / DGN content: vector wires, sharp at every zoom.
        if let Some(def) = crate::entities::underlay::definition(underlay, document) {
            wires.extend(crate::scene::model::underlay_vector::display_wires(
                underlay,
                def,
                &h.value().to_string(),
                bg_color,
            ));
        }
        wires
    }

    /// An MLINE's linetypes are its elements': its own plays no part.
    fn walk_mline(
        &self,
        mline: &document::entities::MLine,
        bases: &mut Vec<WireModel>,
        aabb: [f32; 4],
    ) {
        let Self {
            document,
            active_viewport,
            sel,
            ..
        } = *self;
        if bases.iter().any(|wire| wire.element_linetype.is_some()) && !sel {
            let scale = (self.lt_scale() * PSLT_FACTOR * self.complex_lt_anno()).max(1e-4);
            let mut walked = Vec::with_capacity(bases.len());
            for wire in std::mem::take(bases) {
                walked.extend(walk_mline_element(
                    document,
                    &mline.common.layer,
                    wire,
                    scale,
                    active_viewport,
                ));
            }
            *bases = walked;
            for wire in bases {
                set_wire_aabb(wire, aabb);
            }
        }
    }

    /// The path walked in a complex linetype. `None` leaves `bases` to draw.
    fn walked_linetype(
        &self,
        clt: &crate::catalog::linetypes::ComplexLt,
        bases: &mut Vec<WireModel>,
        look: ProxyInherit,
        aabb: [f32; 4],
    ) -> Option<Vec<WireModel>> {
        let Self {
            document,
            e,
            sel,
            viewport_lt,
            ..
        } = *self;
        let base = bases.first()?;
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
        let scale = (self.lt_scale() * PSLT_FACTOR * self.complex_lt_anno()).max(1e-4);
        // A pattern under the view's pixel is not walked: the base wires
        // draw the path, which looks the same there.
        let period = complex_lt_period(clt, scale);
        let seen = viewport_lt.is_none_or(|lt| period >= lt.min_period);
        // Nothing to walk (pattern blow-up guard): draw the base wires.
        let walked = seen
            .then(|| {
                walk_complex_linetype(
                    &base.name,
                    &path,
                    clt,
                    scale,
                    closure,
                    look.color,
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
            for mut path in std::mem::take(bases) {
                path.display_visible = false;
                path.plot_visible = false;
                path.snap_only = true;
                set_wire_aabb(&mut path, aabb);
                wires.push(path);
            }
            return Some(wires);
        }
        None
    }

    /// DGN line-style: the linetype's real pattern lives in DGN line-style objects
    /// (empty standard LTYPE), so `resolve_complex_lt` sees nothing. Render its
    /// symbol blocks (e.g. a pipe's end circles) at the polyline endpoints and
    /// apply the typed DGN stroke pattern to its parallel walls.
    fn dgn_line_style(
        &self,
        lt_name: &str,
        bases: &mut Vec<WireModel>,
        look: ProxyInherit,
        aabb: [f32; 4],
    ) {
        let Self { document, e, .. } = *self;
        let dgn_syms = convert::dgn_linestyle::symbol_blocks(document, lt_name);
        if dgn_syms.is_empty() {
            return;
        }
        let verts = convert::dgn_linestyle::polyline_points(e);
        let [first, .., last] = verts[..] else {
            return;
        };
        let display_scale = self.lt_scale().max(1.0e-4) as f64;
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
            let rails = self.dgn_walls(lt_name, radius, display_scale, look, aabb);
            if !rails.is_empty() {
                *bases = rails;
            }
        }
        for (i, sym) in dgn_syms.iter().enumerate() {
            let at = if i == 0 { first } else { last };
            bases.extend(self.dgn_symbol(sym, display_scale, at, look, aabb));
        }
    }

    /// The two walls of a pipe `radius` around the host's own line.
    fn dgn_walls(
        &self,
        lt_name: &str,
        radius: f64,
        display_scale: f64,
        look: ProxyInherit,
        aabb: [f32; 4],
    ) -> Vec<WireModel> {
        let Self {
            document,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            e,
            h,
            sel,
            world_per_pixel,
            display_options,
            ..
        } = *self;
        let ProxyInherit {
            color: entity_color,
            aci,
            pattern_length,
            pattern,
            line_weight_px,
        } = look;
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
                    convert::tessellate::WireDraw {
                        selected: sel,
                        color: entity_color,
                        pattern_length,
                        pattern,
                        line_weight_px,
                        anno_scale,
                        annotation_scale_handle,
                        world_per_pixel,
                        bg_color,
                        force_text_strokes: false,
                        display_options,
                    },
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
        rails
    }

    /// One symbol of a DGN line style at `at`.
    fn dgn_symbol(
        &self,
        sym: &convert::dgn_linestyle::DgnSymbol,
        display_scale: f64,
        at: [f64; 3],
        look: ProxyInherit,
        aabb: [f32; 4],
    ) -> Vec<WireModel> {
        let Self {
            document,
            bg_color,
            anno_scale,
            e,
            h,
            world_per_pixel,
            display_options,
            ..
        } = *self;
        let mut wires = convert::dgn_linestyle::place_block_wires(
            document,
            sym.block,
            sym.scale / display_scale,
            at,
            look.color,
            look.line_weight_px,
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
            w.aci = look.aci;
            set_wire_aabb(w, aabb);
            // A wipeout's frame sits ABOVE its own mask: the mask
            // draws at the entity's rank, the frame half a rank
            // closer, so the later mask pass fails the depth test at
            // the frame's pixels instead of erasing it.
            if matches!(e, EntityType::Wipeout(_)) {
                w.set_depth_override(Some(0.5));
            }
        }
        wires
    }
}
