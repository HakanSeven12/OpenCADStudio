//! What a table draws: its grid, fills, texts and the blocks in its cells.

use super::*;
use crate::entities::text_support::MTextLayout;
use document::entities::table::CellStylePropertyFlags as P;

/// A cell that holds blocks, and its edges from the origin of the fragment of
/// the table it is in.
struct BlockSlot<'a> {
    table: &'a Table,
    row: &'a document::entities::table::TableRow,
    column: usize,
    cell: &'a document::entities::table::TableCell,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// A cell's margins as a block is kept between them.
#[derive(Clone, Copy)]
struct BlockMargins {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl BlockSlot<'_> {
    /// The cell, row or column override that sets `property`.
    fn style(&self, property: P) -> Option<&document::entities::table::CellStyle> {
        style_for_property(self.table, self.row, self.column, self.cell, property)
    }

    /// The scale of a block in the cell, and whether it is fitted to the cell.
    fn block_scale(
        &self,
        content: &document::entities::table::CellContent,
        anno_scale: f32,
    ) -> (f64, bool) {
        let cell = self.cell;
        let style_scale = self
            .style(P::BLOCK_SCALE)
            .map(|style| style.scale)
            .filter(|scale| scale.abs() > 1e-9)
            .unwrap_or(1.0);
        let own_scale = content.format_property_flags & P::BLOCK_SCALE.bits() as i32 != 0;
        let content_scale = if own_scale && content.scale.abs() > 1e-9 {
            content.scale
        } else if cell.block_scale.abs() > 1e-9 {
            cell.block_scale
        } else {
            1.0
        };
        let scale = if own_scale {
            content_scale
        } else {
            style_scale.max(content_scale)
        } * anno_scale as f64;
        let auto_scale = cell.auto_fit
            || self
                .style(P::AUTO_SCALE)
                .is_some_and(|style| style.property_flags.contains(P::AUTO_SCALE));
        (scale, auto_scale)
    }

    /// The turn of `content` against the table.
    fn content_rotation(&self, content: &document::entities::table::CellContent) -> f64 {
        if content.format_property_flags & P::ROTATION.bits() as i32 != 0 {
            content.rotation
        } else {
            self.style(P::ROTATION)
                .map(|style| style.rotation)
                .unwrap_or(self.cell.rotation)
        }
    }

    /// The cell's margins: its style override, else the table's.
    fn margins(
        &self,
        table_style: Option<&document::objects::TableStyle>,
        anno_scale: f32,
    ) -> BlockMargins {
        let (table_h_margin, table_v_margin) = resolved_table_margins(self.table, table_style);
        let margin = |property| {
            let horizontal = matches!(property, P::MARGIN_LEFT | P::MARGIN_RIGHT);
            self.style(property)
                .map(|style| match property {
                    P::MARGIN_LEFT => style.margin_left,
                    P::MARGIN_RIGHT => style.margin_right,
                    P::MARGIN_TOP => style.margin_top,
                    _ => style.margin_bottom,
                })
                .unwrap_or(if horizontal {
                    table_h_margin
                } else {
                    table_v_margin
                })
                * anno_scale as f64
        };
        BlockMargins {
            left: margin(P::MARGIN_LEFT),
            right: margin(P::MARGIN_RIGHT),
            top: margin(P::MARGIN_TOP),
            bottom: margin(P::MARGIN_BOTTOM),
        }
    }

    /// The factor that fits a block with these bounds between the margins.
    fn fit(&self, bounds: &document::types::BoundingBox3D, margins: BlockMargins) -> f64 {
        let width = bounds.max.x - bounds.min.x;
        let height = bounds.max.y - bounds.min.y;
        let fit_x = ((self.right - self.left) as f64 - margins.left - margins.right).max(0.0)
            / width.max(1e-9);
        let fit_y = ((self.bottom - self.top) as f64 - margins.top - margins.bottom).max(0.0)
            / height.max(1e-9);
        fit_x.min(fit_y)
    }

    /// The middle of a lone block the cell's alignment places: its rotated,
    /// scaled extents against the cell's margins.
    fn aligned_middle(
        &self,
        alignment: i32,
        bounds: &document::types::BoundingBox3D,
        scale: f64,
        content_rotation: f64,
        margins: BlockMargins,
    ) -> (f64, f64) {
        let (sin, cos) = content_rotation.sin_cos();
        let width = (bounds.max.x - bounds.min.x) * scale.abs();
        let height = (bounds.max.y - bounds.min.y) * scale.abs();
        let half_x = ((width * cos).abs() + (height * sin).abs()) * 0.5;
        let half_y = ((width * sin).abs() + (height * cos).abs()) * 0.5;
        let cell_x = match (alignment - 1).rem_euclid(3) {
            0 => self.left as f64 + margins.left + half_x,
            2 => self.right as f64 - margins.right - half_x,
            _ => (self.left + self.right) as f64 * 0.5,
        };
        let cell_y = match (alignment - 1).div_euclid(3) {
            0 => self.top as f64 + margins.top + half_y,
            2 => self.bottom as f64 - margins.bottom - half_y,
            _ => (self.top + self.bottom) as f64 * 0.5,
        };
        (cell_x, cell_y)
    }
}

/// The attributes of a block in a cell, from the values the cell holds.
fn block_attributes(
    document: &document::Document,
    table: &Table,
    record: &document::tables::BlockRecord,
    content: &document::entities::table::CellContent,
    insert: &document::entities::Insert,
) -> Vec<document::entities::AttributeEntity> {
    use document::entities::{AttributeEntity, EntityType};

    let transform = crate::entities::block_ref::insert_transform(document, insert);
    let mut attributes = Vec::new();
    let attribute_definitions: Vec<_> = record
        .entity_handles
        .iter()
        .filter_map(|handle| match document.get_entity(*handle) {
            Some(EntityType::AttributeDefinition(definition)) => Some(definition),
            _ => None,
        })
        .collect();
    for attribute in &content.attributes {
        let definition = match document.get_entity(attribute.definition_handle) {
            Some(EntityType::AttributeDefinition(definition)) => Some(definition),
            _ => attribute_definitions
                .get(attribute.index.max(0) as usize)
                .copied(),
        };
        let Some(definition) = definition else {
            continue;
        };
        let mut entity =
            AttributeEntity::from_definition(definition, Some(attribute.value.clone()));
        document::Entity::apply_transform(&mut entity, &transform);
        entity.common.handle = table.common.handle;
        attributes.push(entity);
    }
    attributes
}

/// The reference to `record` whose middle (that of `bounds`, else its base
/// point) lies at `position`.
fn block_insert(
    document: &document::Document,
    table: &Table,
    record: &document::tables::BlockRecord,
    (position, rotation, scale): (Vec3, f64, f64),
    bounds: Option<document::types::BoundingBox3D>,
) -> document::entities::Insert {
    use document::entities::Insert;
    use document::types::Vector3;

    let mut insert = Insert::new(
        record.name.clone(),
        Vector3::new(position.x as f64, position.y as f64, position.z as f64),
    );
    insert.common = table.common.clone();
    insert.normal = table.normal;
    insert.rotation = rotation;
    insert.set_x_scale(scale);
    insert.set_y_scale(scale);
    insert.set_z_scale(scale);
    let local_anchor = if let Some(bounds) = bounds {
        (bounds.min + bounds.max) * 0.5
    } else {
        crate::entities::block_ref::block_base_point(document, &record.name)
    };
    let transformed_anchor =
        crate::entities::block_ref::insert_transform(document, &insert)
            .apply(local_anchor);
    insert.insert_point = insert.insert_point
        + Vector3::new(
            position.x as f64 - transformed_anchor.x,
            position.y as f64 - transformed_anchor.y,
            position.z as f64 - transformed_anchor.z,
        );
    insert
}

pub fn block_cell_inserts(
    table: &Table,
    document: &document::Document,
    anno_scale: f32,
) -> Vec<document::entities::Insert> {
    use document::entities::table::ContentLayoutFlags;

    if table.rows.is_empty() || table.columns.is_empty() {
        return Vec::new();
    }
    let (h, down) = table_axes(table);
    let table_style = table.table_style_handle.and_then(|handle| {
        document
            .objects
            .get(&handle)
            .and_then(|object| match object {
                document::objects::ObjectType::TableStyle(style) => Some(&**style),
                _ => None,
            })
    });
    let flow = if resolved_flow_up(table, table_style) {
        -down
    } else {
        down
    };
    let (column_offsets, row_offsets) = table_offsets(table, anno_scale);
    let table_rotation = table
        .horizontal_direction
        .y
        .atan2(table.horizontal_direction.x);
    let mut inserts = Vec::new();

    for (row_index, row) in table.rows.iter().enumerate() {
        for (column_index, cell) in row.cells.iter().enumerate() {
            let Some((_, _, row_end, column_end)) =
                merged_owner_and_span(table, row_index, column_index)
            else {
                continue;
            };
            let block_contents: Vec<_> = cell
                .contents
                .iter()
                .enumerate()
                .filter(|(_, content)| content.block_handle.is_some())
                .collect();
            if block_contents.is_empty() {
                continue;
            }
            let (origin, row_top) = break_frame_for_row(
                table,
                document,
                row_index,
                RowRun { h, down: flow, row_offsets: &row_offsets, scale: anno_scale },
            );
            let row_bottom = row_top
                + row_offsets
                    .get(row_end + 1)
                    .copied()
                    .unwrap_or(row_offsets[row_index])
                - row_offsets[row_index];
            let column_left = column_offsets[column_index];
            let column_right = column_offsets
                .get(column_end + 1)
                .copied()
                .unwrap_or(column_left);
            let slot = BlockSlot {
                table,
                row,
                column: column_index,
                cell,
                left: column_left,
                right: column_right,
                top: row_top,
                bottom: row_bottom,
            };
            let layout = slot
                .style(P::CONTENT_LAYOUT)
                .map(|style| style.layout_flags)
                .unwrap_or(ContentLayoutFlags::FLOW);
            let count = block_contents.len() as f32;

            for (slot_index, (content_index, content)) in block_contents.into_iter().enumerate() {
                let Some(block_handle) = content.block_handle else {
                    continue;
                };
                let Some(record) = document
                    .block_records
                    .iter()
                    .find(|record| record.handle == block_handle)
                else {
                    continue;
                };
                let mut x = (column_left + column_right) * 0.5;
                let mut y = (row_top + row_bottom) * 0.5;
                let mut z = 0.0f32;
                let geometry = resolved_content_geometry(
                    document,
                    table,
                    row_index,
                    column_index,
                    cell,
                    content_index,
                );
                if let Some(geometry) = &geometry {
                    x = column_left + geometry.distance_to_center.x as f32 * anno_scale;
                    y = row_top - geometry.distance_to_center.y as f32 * anno_scale;
                    z = geometry.distance_to_center.z as f32 * anno_scale;
                } else if count > 1.0 {
                    let index = slot_index as f32;
                    if layout.contains(ContentLayoutFlags::STACKED_VERTICAL) {
                        y = row_top + (index + 0.5) * (row_bottom - row_top) / count;
                    } else {
                        x = column_left + (index + 0.5) * (column_right - column_left) / count;
                    }
                }
                let mut position =
                    origin + h * x + flow * y + v3(&table.normal).normalize_or(Vec3::Z) * z;
                let (mut scale, auto_scale) = slot.block_scale(content, anno_scale);
                let block_bounds = crate::entities::bounds::cell_block_bounds(document, &record.name);
                let margins = slot.margins(table_style, anno_scale);
                if let Some(bounds) = block_bounds.filter(|_| auto_scale) {
                    scale *= slot.fit(&bounds, margins);
                }
                let content_rotation = slot.content_rotation(content);
                // A lone block sits where the cell's alignment puts it: its
                // rotated, scaled extents against the cell's margins.
                let placed_here = count <= 1.0 && geometry.is_none();
                if let Some(bounds) = block_bounds.filter(|_| placed_here) {
                    let alignment = slot
                        .style(P::ALIGNMENT)
                        .map(|style| style.alignment)
                        .unwrap_or(5);
                    let (cell_x, cell_y) =
                        slot.aligned_middle(alignment, &bounds, scale, content_rotation, margins);
                    let shift = h * (cell_x as f32 - x) + flow * (cell_y as f32 - y);
                    position += shift;
                }
                let placement = (position, table_rotation + content_rotation, scale);
                let mut insert = block_insert(document, table, record, placement, block_bounds);
                insert.attributes = block_attributes(document, table, record, content, &insert);
                inserts.push(insert);
            }
        }
    }
    inserts
}

/// The borders of a table's cells in its local frame, a NaN point between two
/// lines. A cell with a style of its own hides the borders that style hides;
/// an edge two cells share is drawn once.
fn local_borders(
    table: &Table,
    (h, v_down): (Vec3, Vec3),
    col_offsets: &[f32],
    row_offsets: &[f32],
) -> Vec<[f32; 3]> {
    let mut pts: Vec<[f32; 3]> = Vec::new();
    let mut emitted: rustc_hash::FxHashSet<(i32, i32, i32, i32)> =
        rustc_hash::FxHashSet::default();
    let mut try_add = |a: Vec3, b: Vec3, vis: bool| {
        if !vis {
            return;
        }
        let key = (
            (a.x * 1_000.0) as i32,
            (a.y * 1_000.0) as i32,
            (b.x * 1_000.0) as i32,
            (b.y * 1_000.0) as i32,
        );
        let key_rev = (key.2, key.3, key.0, key.1);
        if emitted.contains(&key) || emitted.contains(&key_rev) {
            return;
        }
        emitted.insert(key);
        if !pts.is_empty() {
            pts.push([f32::NAN; 3]);
        }
        pts.push(a.to_array());
        pts.push(b.to_array());
    };
    for (ri, row) in table.rows.iter().enumerate() {
        let (row_top, row_bot) = (row_offsets[ri], row_offsets[ri + 1]);
        for (ci, cell) in row.cells.iter().enumerate() {
            let Some((col_left, col_right)) = column_edges(col_offsets, ci) else {
                break;
            };
            // Default to visible when no style override is present.
            let (top_vis, right_vis, bottom_vis, left_vis) = cell
                .style
                .as_ref()
                .map(|s| {
                    (
                        !s.top_border.invisible,
                        !s.right_border.invisible,
                        !s.bottom_border.invisible,
                        !s.left_border.invisible,
                    )
                })
                .unwrap_or((true, true, true, true));
            let tl = h * col_left + v_down * row_top;
            let tr = h * col_right + v_down * row_top;
            let br_ = h * col_right + v_down * row_bot;
            let bl = h * col_left + v_down * row_bot;
            try_add(tl, tr, top_vis);
            try_add(tr, br_, right_vis);
            try_add(bl, br_, bottom_vis);
            try_add(tl, bl, left_vis);
        }
    }
    pts
}

/// The left and right edge of column `ci`. A cell one past the last column
/// is one unit wide; further ones have no place.
fn column_edges(col_offsets: &[f32], ci: usize) -> Option<(f32, f32)> {
    let left = *col_offsets.get(ci)?;
    Some((left, col_offsets.get(ci + 1).copied().unwrap_or(left + 1.0)))
}

/// Lays out the texts of a table's cells in its local frame.
struct CellTexts<'a> {
    table: &'a Table,
    document: &'a document::Document,
    table_style: Option<&'a document::objects::TableStyle>,
    title_suppressed: bool,
    header_suppressed: bool,
    text_styles: CellTextStyles,
    h: Vec3,
    v_down: Vec3,
}

impl CellTexts<'_> {
    /// The text of a cell between `[left, right, top, bottom]`, or none for
    /// an empty cell.
    ///
    /// Defaults come from the table style, with per-cell overrides on top.
    /// Resolution order (text height, text style, alignment):
    ///   1. CellContent.* (per-content explicit override)
    ///   2. CellStyle.*   (per-cell explicit override)
    ///   3. TableStyle.<row_kind>_row_style.* (table-wide default for this row class)
    ///   4. compiled-in fallback (0.18 / "txt" / MiddleCenter)
    fn layout(
        &self,
        ri: usize,
        ci: usize,
        [col_left, col_right, row_top, row_bot]: [f32; 4],
    ) -> Option<MTextLayout> {
        let table = self.table;
        let row = &table.rows[ri];
        let cell = &row.cells[ci];
        // What the cell shows (a field's value, a formula's result),
        // as for a table drawn from its cells outside a block.
        let content = cell.contents.first()?;
        let shown = content_display_value(self.document, table, content);
        if shown.is_empty() {
            return None;
        }
        // The cell style the cell draws with: its own id, else its
        // column's, else its row's; a named (non-role) style by id.
        let first_id = [
            cell.style_id,
            table.columns.get(ci).map_or(0, |column| column.style_id),
            row.style_id,
        ]
        .into_iter()
        .find(|id| *id != 0);
        let named_cell = self
            .table_style
            .zip(first_id.filter(|id| *id > 3))
            .and_then(|(ts, id)| ts.cell_style_by_id(id))
            .map(|named| named.cell_style.to_row_style());
        let row_style = named_cell.as_ref().or_else(|| {
            self.table_style.map(|ts| {
                match cell_role_kind(
                    table,
                    self.title_suppressed,
                    self.header_suppressed,
                    ri,
                    ci,
                ) {
                    0 => &ts.title_row_style,
                    1 => &ts.header_row_style,
                    _ => &ts.data_row_style,
                }
            })
        });
        let col_width = table.columns.get(ci).map_or(1.0, |c| c.width as f32);

        // Resolve text height: content → cell-style → row-style → 0.18.
        let cell_h = cell_text_height(
            table,
            row,
            ci,
            cell,
            content,
            row_style.map(|s| s.text_height),
        )
        .or_else(|| {
            cell.style
                .as_ref()
                .map(|s| s.text_height)
                .filter(|h| *h > 1e-6)
        })
        .or_else(|| row_style.map(|s| s.text_height).filter(|h| *h > 1e-6))
        .map(|h| h as f32)
        .unwrap_or(0.18);
        let margin = cell_h * 0.5_f32;

        // Resolve text-style handle: content → cell-style → row-style. The
        // handle on the cell's own style record comes before the row style.
        let own_style = cell.style.as_ref().and_then(|s| s.text_style_handle);
        let style_handle = cell_text_style_or_standard(
            self.document,
            table,
            row,
            ci,
            cell,
            Some(content),
            known_text_style(self.document, own_style)
                .or_else(|| row_style_text_style(self.document, row_style)),
        );

        // Alignment resolution: cell.style.alignment (1-9) overrides;
        // otherwise fall back to row_style.alignment, then MiddleCenter.
        let align = cell
            .style
            .as_ref()
            .map(|s| s.alignment)
            .filter(|a| *a != 0)
            .or_else(|| row_style.map(|s| s.alignment as i32))
            .unwrap_or(5);
        let horiz = ((align - 1).rem_euclid(3)) + 1; // 1=left, 2=center, 3=right
        let vert = ((align - 1) / 3) + 1; // 1=top, 2=middle, 3=bottom

        // Position the cell's MText block anchor at the requested
        // alignment corner / midpoint of the cell's content area.
        let (x_offset, attach_h_anchor) = match horiz {
            1 => (col_left + margin, 0.0_f32),
            3 => (col_right - margin, 1.0_f32),
            _ => (col_left + col_width * 0.5, 0.5_f32),
        };
        let (y_offset, v_anchor) = match vert {
            1 => (row_top + margin, MTextVAnchor::Top),
            3 => (row_bot - margin, MTextVAnchor::Bottom),
            _ => ((row_top + row_bot) * 0.5, MTextVAnchor::Middle),
        };
        let text_origin = self.h * x_offset + self.v_down * y_offset;

        Some(layout_mtext(&MTextRenderOpts {
            layer_color: None,
            // Not an MTEXT: text in a fixed box, never columnar.
            columns: Default::default(),
            value: &shown,
            insertion: [text_origin.x as f64, text_origin.y as f64, 0.0],
            height: cell_h,
            // Wraps within the cell like the drawn table does.
            rect_w: (col_width - 2.0 * margin).max(0.0),
            // Content rotation (radians) on top of table cell rotation.
            rotation: content.rotation as f32 + cell.rotation as f32,
            style: self.text_styles.get(style_handle),
            attach_h_anchor,
            v_anchor,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: true,
        }))
    }
}

/// Adds a cell's text to the table's lines and fills.
/// Per-run inline `\C` / `\c` colour is dropped here because the
/// table emits a single RenderObject::Lines for borders + text;
/// tracking it would require splitting the table into multiple
/// WireModels per cell colour. Borders + uniform-coloured runs
/// honour the entity's outer colour.
fn push_text(layout: &MTextLayout, pts: &mut Vec<[f32; 3]>, tris_pts: &mut Vec<[f32; 3]>) {
    for ts in &layout.strokes {
        let ox = ts.origin[0] as f32;
        let oy = ts.origin[1] as f32;
        let (strokes, fills) = ts.outlines();
        for stroke in strokes.iter() {
            if stroke.len() < 2 {
                continue;
            }
            if !pts.is_empty() {
                pts.push([f32::NAN; 3]);
            }
            for &[x, y] in stroke {
                pts.push([x + ox, y + oy, 0.0]);
            }
        }
        for &[x, y] in fills.iter() {
            tris_pts.push([x + ox, y + oy, 0.0]);
        }
    }
}

impl RenderConvertible for Table {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        if self.rows.is_empty() || self.columns.is_empty() {
            return None;
        }

        // Lay the table out in a local frame with the origin at zero. The world
        // insertion point is added back as f64 at the widening step below, so
        // large coordinates (UTM etc.) keep full precision instead of snapping
        // onto the coarse f32 grid — which would collide cell-text baselines and
        // overflow the integer border-dedup keys.
        let base = [
            self.insertion_point.x,
            self.insertion_point.y,
            self.insertion_point.z,
        ];
        let (h, v_down) = table_axes(self);
        let (col_offsets, row_offsets) = table_offsets(self, 1.0);

        let mut pts = local_borders(self, (h, v_down), &col_offsets, &row_offsets);
        let mut tris_pts: Vec<[f32; 3]> = Vec::new();

        let table_style: Option<&document::objects::TableStyle> =
            self.table_style_handle.and_then(|h| {
                document.objects.get(&h).and_then(|obj| match obj {
                    document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                    _ => None,
                })
            });
        let texts = CellTexts {
            table: self,
            document,
            table_style,
            title_suppressed: resolved_title_suppressed(self, table_style),
            header_suppressed: resolved_header_suppressed(self, table_style),
            text_styles: CellTextStyles::of(document),
            h,
            v_down,
        };
        for (ri, row) in self.rows.iter().enumerate() {
            for ci in 0..row.cells.len() {
                let Some((col_left, col_right)) = column_edges(&col_offsets, ci) else {
                    break;
                };
                let edges = [col_left, col_right, row_offsets[ri], row_offsets[ri + 1]];
                if let Some(layout) = texts.layout(ri, ci, edges) {
                    push_text(&layout, &mut pts, &mut tris_pts);
                }
            }
        }

        // The layout above is in a local f32 frame (small magnitudes). Widen to
        // f64 and add the world insertion so the absolute position carries full
        // precision; tessellate.rs then applies world_offset.
        let pts_f64: Vec<[f64; 3]> = pts
            .into_iter()
            .map(|[x, y, z]| {
                if x.is_nan() {
                    [f64::NAN, f64::NAN, f64::NAN]
                } else {
                    [x as f64 + base[0], y as f64 + base[1], z as f64 + base[2]]
                }
            })
            .collect();
        let fill_tris_f64: Vec<[f64; 3]> = tris_pts
            .into_iter()
            .map(|[x, y, z]| [x as f64 + base[0], y as f64 + base[1], z as f64 + base[2]])
            .collect();
        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(pts_f64),
            snap_pts: vec![(
                glam::DVec3::new(
                    self.insertion_point.x,
                    self.insertion_point.y,
                    self.insertion_point.z,
                ),
                SnapHint::Insertion,
            )],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: fill_tris_f64,
        })
    }
}
