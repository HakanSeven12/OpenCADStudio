//! Automatic Model Space frame detection, ordering, preview wire generation,
//! and filename helpers for batch MultiPlot (#2326).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use document::entities::{EntityType, Insert, LwPolyline, Polyline2D};
use document::types::Vector3;
use document::{Document, Handle};
use glam::DVec3;
use ocs_model::display::wire_model::WireModel;

use crate::command::result::HostRequest;
use crate::command::{CadCommand, CmdResult, DragSelection, EntityPickOptions};
use crate::t;

/// Maximum nested `Insert` depth traversed during Model Space frame scans.
const MAX_NESTING_DEPTH: usize = 16;

/// Prefix tagged on preview wires owned by the MultiPlot dialog so closing or
/// updating never clobbers unrelated command previews.
pub const PREVIEW_WIRE_NAME: &str = "multiplot_preview";

/// How drawing frames are discovered in Model Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FrameDetectMode {
    #[default]
    Block,
    Layer,
}

/// Page ordering strategy applied to detected frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FrameSortOrder {
    #[default]
    LeftToRightTopToBottom,
    TopToBottomLeftToRight,
    ByAttribute,
    Manual,
}

/// Paper orientation override for MultiPlot output pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MultiPlotOrientation {
    #[default]
    Auto,
    Landscape,
    Portrait,
}

/// Whether MultiPlot produces one multi-page PDF or one PDF per frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MultiPlotOutputMode {
    #[default]
    SinglePdf,
    IndividualPdfs,
}

/// A single detected rectangular drawing/title-block frame in Model Space.
#[derive(Clone, Debug)]
pub struct DetectedFrame {
    pub handle: Handle,
    pub origin: [f64; 2],
    pub width: f64,
    pub height: f64,
    /// Counter-clockwise angle (radians) of the frame's local +X edge from WCS +X.
    pub rotation: f64,
    pub label: String,
    pub source_name: String,
    pub attributes: BTreeMap<String, String>,
    pub enabled: bool,
}

impl DetectedFrame {
    /// Four corners of the oriented frame in counter-clockwise WCS order:
    /// `[bottom-left, bottom-right, top-right, top-left]`.
    pub fn corners(&self) -> [[f64; 2]; 4] {
        let (sin, cos) = self.rotation.sin_cos();
        let u = [cos * self.width, sin * self.width];
        let v = [-sin * self.height, cos * self.height];
        let o = self.origin;
        [
            o,
            [o[0] + u[0], o[1] + u[1]],
            [o[0] + u[0] + v[0], o[1] + u[1] + v[1]],
            [o[0] + v[0], o[1] + v[1]],
        ]
    }

    /// World-space geometric center of the frame.
    pub fn center(&self) -> [f64; 2] {
        let c = self.corners();
        [(c[0][0] + c[2][0]) * 0.5, (c[0][1] + c[2][1]) * 0.5]
    }

    /// Axis-aligned world-space bounding box `[min_x, min_y, max_x, max_y]`.
    pub fn wcs_aabb(&self) -> [f64; 4] {
        let corners = self.corners();
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for [x, y] in corners {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        [min_x, min_y, max_x, max_y]
    }

    /// Window `(x0, y0, x1, y1)` in the frame's own rotated axes (matching
    /// `content_rotation = -self.rotation` in PDF export).
    pub fn turned_window(&self) -> (f64, f64, f64, f64) {
        let (sin, cos) = self.rotation.sin_cos();
        let [ox, oy] = self.origin;
        let x0 = ox * cos + oy * sin;
        let y0 = -ox * sin + oy * cos;
        (x0, y0, x0 + self.width, y0 + self.height)
    }
}

/// Smart dropdown entry for block or layer selection in the MultiPlot dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetChoice {
    pub name: String,
    pub count: usize,
    pub label: String,
}

/// Result of inspecting a user-picked sample entity in Model Space.
#[derive(Clone, Debug, PartialEq)]
pub enum SamplePickResult {
    Block {
        block_name: String,
    },
    Layer {
        layer_name: String,
        sample_size: Option<[f64; 2]>,
        matched_rect: bool,
    },
}

/// Parameters controlling a Model Space frame scan.
#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub mode: FrameDetectMode,
    pub target_name: String,
    pub include_nested: bool,
    pub sort_order: FrameSortOrder,
    pub sort_attribute: String,
    /// Optional `[width, height]` filter (±5%, orientation-agnostic) for Layer mode.
    pub sample_size: Option<[f64; 2]>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            mode: FrameDetectMode::Block,
            target_name: String::new(),
            include_nested: true,
            sort_order: FrameSortOrder::LeftToRightTopToBottom,
            sort_attribute: String::new(),
            sample_size: None,
        }
    }
}

/// 2-D affine transform mapping `(x, y) -> (a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Clone, Copy, Debug)]
struct Affine2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Affine2D {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn apply(&self, x: f64, y: f64) -> [f64; 2] {
        [self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty]
    }

    fn then(&self, inner: &Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    fn from_insert_cell(doc: &Document, insert: &Insert, cell: Vector3) -> Self {
        let base = ocs_model::entities::block_ref::block_base_point(doc, &insert.block_name);
        let sx = insert.x_scale();
        let sy = insert.y_scale();
        let (sin, cos) = insert.rotation.sin_cos();
        let a = cos * sx;
        let b = sin * sx;
        let c = -sin * sy;
        let d = cos * sy;
        let tx = cell.x - (a * base.x + c * base.y);
        let ty = cell.y - (b * base.x + d * base.y);
        Self { a, b, c, d, tx, ty }
    }

    /// Transform for corners that are already relative to the block's base point
    /// (such as `block_definition_bounds` results).
    fn from_insert_cell_relative(insert: &Insert, cell: Vector3) -> Self {
        let sx = insert.x_scale();
        let sy = insert.y_scale();
        let (sin, cos) = insert.rotation.sin_cos();
        Self {
            a: cos * sx,
            b: sin * sx,
            c: -sin * sy,
            d: cos * sy,
            tx: cell.x,
            ty: cell.y,
        }
    }
}

fn model_space_handle(doc: &Document) -> Handle {
    doc.block_records
        .get("*Model_Space")
        .map(|r| r.handle)
        .unwrap_or(Handle::NULL)
}

fn is_model_space_entity(entity: &EntityType, ms: Handle, non_ms: &HashSet<Handle>) -> bool {
    let common = entity.common();
    if non_ms.contains(&common.handle) {
        return false;
    }
    let owner = common.owner_handle;
    owner == ms || owner.is_null()
}

fn non_model_space_block_handles(doc: &Document) -> HashSet<Handle> {
    let mut handles = HashSet::new();
    for record in doc.block_records.iter() {
        if record.name.eq_ignore_ascii_case("*Model_Space") {
            continue;
        }
        handles.extend(record.entity_handles.iter().copied());
        if !record.block_entity_handle.is_null() {
            handles.insert(record.block_entity_handle);
        }
        if !record.block_end_handle.is_null() {
            handles.insert(record.block_end_handle);
        }
    }
    handles
}

fn effective_layer_name<'a>(own: &'a str, parent: &'a str) -> &'a str {
    if !parent.is_empty() && own == "0" {
        parent
    } else {
        own
    }
}

fn insert_cells(insert: &Insert) -> Vec<Vector3> {
    if insert.is_minsert() {
        insert.array_points()
    } else {
        vec![insert.insert_point]
    }
}

/// Unique non-anonymous block names referenced in Model Space (including nested blocks).
pub fn list_model_space_blocks(doc: &Document) -> Vec<String> {
    let ms = model_space_handle(doc);
    let non_ms = non_model_space_block_handles(doc);
    let mut seen = BTreeMap::<String, String>::new();
    let mut visited_defs = HashSet::<String>::new();
    for entity in doc.entities() {
        if !is_model_space_entity(entity, ms, &non_ms) || entity.common().invisible {
            continue;
        }
        if let EntityType::Insert(insert) = entity {
            collect_block_names_rec(doc, &insert.block_name, &mut seen, &mut visited_defs, 0);
        }
    }
    seen.into_values().collect()
}

fn collect_block_names_rec(
    doc: &Document,
    name: &str,
    seen: &mut BTreeMap<String, String>,
    visited_defs: &mut HashSet<String>,
    depth: usize,
) {
    if name.is_empty() || name.starts_with('*') || depth >= MAX_NESTING_DEPTH {
        return;
    }
    let key = name.to_ascii_lowercase();
    seen.entry(key.clone()).or_insert_with(|| name.to_string());
    if !visited_defs.insert(key) {
        return;
    }
    if let Some(record) = doc.block_records.get(name) {
        for &h in &record.entity_handles {
            if let Some(EntityType::Insert(nested)) = doc.get_entity(h) {
                collect_block_names_rec(doc, &nested.block_name, seen, visited_defs, depth + 1);
            }
        }
    }
}

/// Unique layer names present in the drawing / Model Space, sorted case-insensitively.
pub fn list_model_space_layers(doc: &Document) -> Vec<String> {
    let ms = model_space_handle(doc);
    let non_ms = non_model_space_block_handles(doc);
    let mut seen = BTreeMap::<String, String>::new();
    for layer in doc.layers.iter() {
        let name = layer.name.trim();
        if !name.is_empty() {
            seen.entry(name.to_ascii_lowercase())
                .or_insert_with(|| name.to_string());
        }
    }
    for entity in doc.entities() {
        if is_model_space_entity(entity, ms, &non_ms) {
            let name = entity.common().layer.trim();
            if !name.is_empty() {
                seen.entry(name.to_ascii_lowercase())
                    .or_insert_with(|| name.to_string());
            }
        }
    }
    seen.into_values().collect()
}

/// Unique uppercase attribute tags present across detected frames.
pub fn collect_attribute_tags(frames: &[DetectedFrame]) -> Vec<String> {
    let mut tags = BTreeSet::new();
    for frame in frames {
        for key in frame.attributes.keys() {
            tags.insert(key.clone());
        }
    }
    tags.into_iter().collect()
}

pub fn format_short_dim(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

/// Smart-sorted block choices for the MultiPlot dropdown: prioritizes blocks
/// referenced >= 2 times, then larger bounding-box area, then count, then name.
pub fn list_model_space_block_choices(doc: &Document) -> Vec<TargetChoice> {
    let ms = model_space_handle(doc);
    let non_ms = non_model_space_block_handles(doc);
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for entity in doc.entities() {
        if !is_model_space_entity(entity, ms, &non_ms) || entity.common().invisible {
            continue;
        }
        if let EntityType::Insert(insert) = entity {
            let mut active_path = HashSet::new();
            count_block_refs_rec(doc, insert, &mut counts, &mut active_path, 0);
        }
    }

    let mut entries: Vec<(String, usize, f64, f64, f64)> = counts
        .into_values()
        .map(|(name, count)| {
            let (w, h) = ocs_model::entities::bounds::block_definition_bounds(doc, &name)
                .map(|b| ((b.max.x - b.min.x).abs(), (b.max.y - b.min.y).abs()))
                .unwrap_or((0.0, 0.0));
            let area = if w > 1e-3 && h > 1e-3 { w * h } else { 0.0 };
            (name, count, w, h, area)
        })
        .collect();

    entries.sort_by(|a, b| {
        (b.1 >= 2)
            .cmp(&(a.1 >= 2))
            .then_with(|| b.4.total_cmp(&a.4))
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });

    entries
        .into_iter()
        .map(|(name, count, w, h, _)| {
            let label = if w > 1e-3 && h > 1e-3 {
                format!(
                    "{name}  ({count} · {}×{})",
                    format_short_dim(w),
                    format_short_dim(h)
                )
            } else {
                format!("{name}  ({count})")
            };
            TargetChoice { name, count, label }
        })
        .collect()
}

fn count_block_refs_rec(
    doc: &Document,
    insert: &Insert,
    counts: &mut HashMap<String, (String, usize)>,
    active_path: &mut HashSet<String>,
    depth: usize,
) {
    let name = insert.block_name.trim();
    if name.is_empty() || name.starts_with('*') || depth >= MAX_NESTING_DEPTH {
        return;
    }
    let key = name.to_ascii_lowercase();
    let cell_count = (insert.row_count.max(1) as usize) * (insert.column_count.max(1) as usize);
    let entry = counts
        .entry(key.clone())
        .or_insert_with(|| (name.to_string(), 0));
    entry.1 += cell_count;

    if !active_path.insert(key.clone()) {
        return;
    }
    if let Some(record) = doc.block_records.get(name) {
        for &h in &record.entity_handles {
            if let Some(EntityType::Insert(nested)) = doc.get_entity(h) {
                count_block_refs_rec(doc, nested, counts, active_path, depth + 1);
            }
        }
    }
    active_path.remove(&key);
}

type LineSeg2D = ([f64; 2], [f64; 2], Handle);

/// Smart-sorted layer choices for the MultiPlot dropdown: counts valid
/// rectangular frames (closed polylines + 4-LINE loops) per layer and puts
/// layers with detected frames first.
pub fn list_model_space_layer_choices(doc: &Document, include_nested: bool) -> Vec<TargetChoice> {
    let all_layers = list_model_space_layers(doc);
    let ms = model_space_handle(doc);
    let non_ms = non_model_space_block_handles(doc);

    let mut per_layer_polys: HashMap<String, Vec<DetectedFrame>> = HashMap::new();
    let mut per_layer_lines: HashMap<String, Vec<LineSeg2D>> = HashMap::new();
    for entity in doc.entities() {
        if !is_model_space_entity(entity, ms, &non_ms) || entity.common().invisible {
            continue;
        }
        collect_layer_candidates_rec(
            doc,
            entity,
            entity.common().handle,
            Affine2D::IDENTITY,
            "",
            include_nested,
            0,
            &mut per_layer_polys,
            &mut per_layer_lines,
        );
    }

    let mut entries: Vec<(String, usize)> = all_layers
        .into_iter()
        .map(|name| {
            let key = name.to_ascii_lowercase();
            let mut raw = per_layer_polys.remove(&key).unwrap_or_default();
            if let Some(segs) = per_layer_lines.remove(&key) {
                for (frame, _) in detect_4line_rectangles(&segs, &name) {
                    raw.push(frame);
                }
            }
            let count = if raw.is_empty() {
                0
            } else {
                suppress_inner_margin_frames(deduplicate_frames(raw)).len()
            };
            (name, count)
        })
        .collect();

    entries.sort_by(|a, b| {
        (b.1 > 0)
            .cmp(&(a.1 > 0))
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });

    entries
        .into_iter()
        .map(|(name, count)| {
            let label = if count > 0 {
                format!("{name}  ({count} frames)")
            } else {
                name.clone()
            };
            TargetChoice { name, count, label }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn collect_layer_candidates_rec(
    doc: &Document,
    entity: &EntityType,
    root_handle: Handle,
    xform: Affine2D,
    parent_layer: &str,
    include_nested: bool,
    depth: usize,
    polys: &mut HashMap<String, Vec<DetectedFrame>>,
    lines: &mut HashMap<String, Vec<LineSeg2D>>,
) {
    if entity.common().invisible {
        return;
    }
    let layer = effective_layer_name(&entity.common().layer, parent_layer);
    let key = layer.to_ascii_lowercase();
    match entity {
        EntityType::Insert(insert) if include_nested && depth < MAX_NESTING_DEPTH => {
            if let Some(record) = doc.block_records.get(&insert.block_name) {
                for cell in insert_cells(insert) {
                    let next_xform = xform.then(&Affine2D::from_insert_cell(doc, insert, cell));
                    for &h in &record.entity_handles {
                        if let Some(child) = doc.get_entity(h) {
                            collect_layer_candidates_rec(
                                doc,
                                child,
                                root_handle,
                                next_xform,
                                layer,
                                include_nested,
                                depth + 1,
                                polys,
                                lines,
                            );
                        }
                    }
                }
            }
        }
        EntityType::LwPolyline(pl) => {
            if let Some(pts) = closed_lwpolyline_points(pl) {
                if let Some(frame) =
                    frame_from_polygon(root_handle, &pts, xform, layer.to_string())
                {
                    polys.entry(key).or_default().push(frame);
                }
            }
        }
        EntityType::Polyline2D(pl) => {
            if let Some(pts) = closed_polyline2d_points(pl) {
                if let Some(frame) =
                    frame_from_polygon(root_handle, &pts, xform, layer.to_string())
                {
                    polys.entry(key).or_default().push(frame);
                }
            }
        }
        EntityType::Line(line) => {
            let p1 = xform.apply(line.start.x, line.start.y);
            let p2 = xform.apply(line.end.x, line.end.y);
            lines.entry(key).or_default().push((p1, p2, root_handle));
        }
        _ => {}
    }
}

/// Inspect a user-picked sample entity from Model Space and infer the matching
/// block name or layer (+ rectangle size when a closed polyline or 4-LINE border).
pub fn inspect_sample_entity(
    doc: &Document,
    handle: Handle,
    include_nested: bool,
) -> Option<SamplePickResult> {
    let entity = doc.get_entity(handle)?;
    match entity {
        EntityType::Insert(insert) => Some(SamplePickResult::Block {
            block_name: insert.block_name.clone(),
        }),
        EntityType::LwPolyline(pl) => {
            let frame = closed_lwpolyline_points(pl).and_then(|pts| {
                frame_from_polygon(handle, &pts, Affine2D::IDENTITY, pl.common.layer.clone())
            });
            Some(SamplePickResult::Layer {
                layer_name: pl.common.layer.clone(),
                sample_size: frame.as_ref().map(|f| [f.width, f.height]),
                matched_rect: frame.is_some(),
            })
        }
        EntityType::Polyline2D(pl) => {
            let frame = closed_polyline2d_points(pl).and_then(|pts| {
                frame_from_polygon(handle, &pts, Affine2D::IDENTITY, pl.common.layer.clone())
            });
            Some(SamplePickResult::Layer {
                layer_name: pl.common.layer.clone(),
                sample_size: frame.as_ref().map(|f| [f.width, f.height]),
                matched_rect: frame.is_some(),
            })
        }
        EntityType::Line(line) => {
            let layer_name = line.common.layer.clone();
            let ms = model_space_handle(doc);
            let non_ms = non_model_space_block_handles(doc);
            let mut segs = Vec::new();
            for e in doc.entities() {
                if !is_model_space_entity(e, ms, &non_ms) || e.common().invisible {
                    continue;
                }
                collect_layer_lines_rec(
                    doc,
                    e,
                    e.common().handle,
                    Affine2D::IDENTITY,
                    "",
                    &layer_name,
                    include_nested,
                    0,
                    &mut segs,
                );
            }
            let rects = detect_4line_rectangles(&segs, &layer_name);
            let best = rects
                .into_iter()
                .filter(|(_, edge_handles)| edge_handles.contains(&handle))
                .max_by(|(a, _), (b, _)| (a.width * a.height).total_cmp(&(b.width * b.height)));
            Some(SamplePickResult::Layer {
                layer_name,
                sample_size: best.as_ref().map(|(f, _)| [f.width, f.height]),
                matched_rect: best.is_some(),
            })
        }
        other => Some(SamplePickResult::Layer {
            layer_name: other.common().layer.clone(),
            sample_size: None,
            matched_rect: false,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_layer_lines_rec(
    doc: &Document,
    entity: &EntityType,
    root_handle: Handle,
    xform: Affine2D,
    parent_layer: &str,
    target_layer: &str,
    include_nested: bool,
    depth: usize,
    out: &mut Vec<([f64; 2], [f64; 2], Handle)>,
) {
    if entity.common().invisible {
        return;
    }
    let layer = effective_layer_name(&entity.common().layer, parent_layer);
    match entity {
        EntityType::Insert(insert) if include_nested && depth < MAX_NESTING_DEPTH => {
            if let Some(record) = doc.block_records.get(&insert.block_name) {
                for cell in insert_cells(insert) {
                    let next_xform = xform.then(&Affine2D::from_insert_cell(doc, insert, cell));
                    for &h in &record.entity_handles {
                        if let Some(child) = doc.get_entity(h) {
                            collect_layer_lines_rec(
                                doc,
                                child,
                                root_handle,
                                next_xform,
                                layer,
                                target_layer,
                                include_nested,
                                depth + 1,
                                out,
                            );
                        }
                    }
                }
            }
        }
        EntityType::Line(line) if layer.eq_ignore_ascii_case(target_layer.trim()) => {
            let p1 = xform.apply(line.start.x, line.start.y);
            let p2 = xform.apply(line.end.x, line.end.y);
            out.push((p1, p2, root_handle));
        }
        _ => {}
    }
}

/// Scan Model Space for rectangular drawing frames matching `opts`, deduplicate
/// overlapping frames, sort them, and assign sheet labels.
pub fn detect_model_space_frames(doc: &Document, opts: &ScanOptions) -> Vec<DetectedFrame> {
    let target = opts.target_name.trim();
    if target.is_empty() {
        return Vec::new();
    }
    let ms = model_space_handle(doc);
    let non_ms = non_model_space_block_handles(doc);
    let mut raw = Vec::new();
    let mut layer_lines = Vec::new();
    for entity in doc.entities() {
        if !is_model_space_entity(entity, ms, &non_ms) || entity.common().invisible {
            continue;
        }
        scan_entity(
            doc,
            entity,
            entity.common().handle,
            Affine2D::IDENTITY,
            "",
            opts,
            0,
            &mut raw,
            &mut layer_lines,
        );
    }
    if opts.mode == FrameDetectMode::Layer && !layer_lines.is_empty() {
        for (frame, _) in detect_4line_rectangles(&layer_lines, target) {
            raw.push(frame);
        }
    }
    let mut frames = deduplicate_frames(raw);
    if opts.mode == FrameDetectMode::Layer {
        frames = suppress_inner_margin_frames(frames);
        if let Some(sample_size) = opts.sample_size {
            frames.retain(|f| matches_sample_size(f, sample_size));
        }
    }
    sort_frames(&mut frames, opts.sort_order, &opts.sort_attribute);
    refresh_frame_labels(&mut frames, &opts.sort_attribute);
    frames
}

#[allow(clippy::too_many_arguments)]
fn scan_entity(
    doc: &Document,
    entity: &EntityType,
    root_handle: Handle,
    xform: Affine2D,
    parent_layer: &str,
    opts: &ScanOptions,
    depth: usize,
    out: &mut Vec<DetectedFrame>,
    layer_lines: &mut Vec<([f64; 2], [f64; 2], Handle)>,
) {
    if entity.common().invisible {
        return;
    }
    let layer = effective_layer_name(&entity.common().layer, parent_layer);
    match entity {
        EntityType::Insert(insert) => {
            let cells = insert_cells(insert);
            if opts.mode == FrameDetectMode::Block
                && insert.block_name.eq_ignore_ascii_case(opts.target_name.trim())
            {
                if let Some(local) =
                    ocs_model::entities::bounds::block_definition_bounds(doc, &insert.block_name)
                {
                    let attrs = extract_attributes(insert);
                    for cell in &cells {
                        let cell_xform =
                            xform.then(&Affine2D::from_insert_cell_relative(insert, *cell));
                        let p0 = cell_xform.apply(local.min.x, local.min.y);
                        let p1 = cell_xform.apply(local.max.x, local.min.y);
                        let p3 = cell_xform.apply(local.min.x, local.max.y);
                        if let Some(frame) = frame_from_axes(
                            root_handle,
                            p0,
                            p1,
                            p3,
                            insert.block_name.clone(),
                            attrs.clone(),
                        ) {
                            out.push(frame);
                        }
                    }
                }
                return;
            }
            if opts.include_nested && depth < MAX_NESTING_DEPTH {
                if let Some(record) = doc.block_records.get(&insert.block_name) {
                    for cell in cells {
                        let next_xform = xform.then(&Affine2D::from_insert_cell(doc, insert, cell));
                        for &h in &record.entity_handles {
                            if let Some(child) = doc.get_entity(h) {
                                scan_entity(
                                    doc,
                                    child,
                                    root_handle,
                                    next_xform,
                                    layer,
                                    opts,
                                    depth + 1,
                                    out,
                                    layer_lines,
                                );
                            }
                        }
                    }
                }
            }
        }
        EntityType::LwPolyline(pl)
            if opts.mode == FrameDetectMode::Layer
                && layer.eq_ignore_ascii_case(opts.target_name.trim()) =>
        {
            if let Some(pts) = closed_lwpolyline_points(pl) {
                if let Some(frame) =
                    frame_from_polygon(root_handle, &pts, xform, layer.to_string())
                {
                    out.push(frame);
                }
            }
        }
        EntityType::Polyline2D(pl)
            if opts.mode == FrameDetectMode::Layer
                && layer.eq_ignore_ascii_case(opts.target_name.trim()) =>
        {
            if let Some(pts) = closed_polyline2d_points(pl) {
                if let Some(frame) =
                    frame_from_polygon(root_handle, &pts, xform, layer.to_string())
                {
                    out.push(frame);
                }
            }
        }
        EntityType::Line(line)
            if opts.mode == FrameDetectMode::Layer
                && layer.eq_ignore_ascii_case(opts.target_name.trim()) =>
        {
            let p1 = xform.apply(line.start.x, line.start.y);
            let p2 = xform.apply(line.end.x, line.end.y);
            layer_lines.push((p1, p2, root_handle));
        }
        _ => {}
    }
}

fn extract_attributes(insert: &Insert) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for attr in &insert.attributes {
        let tag = attr.tag.trim().to_ascii_uppercase();
        let val = attr.value.trim().to_string();
        if !tag.is_empty() && !val.is_empty() {
            map.entry(tag).or_insert(val);
        }
    }
    map
}

fn frame_from_axes(
    handle: Handle,
    p0: [f64; 2],
    p1: [f64; 2],
    p3: [f64; 2],
    source_name: String,
    attributes: BTreeMap<String, String>,
) -> Option<DetectedFrame> {
    let mut origin = p0;
    let mut ux = p1[0] - p0[0];
    let mut uy = p1[1] - p0[1];
    let vx = p3[0] - p0[0];
    let vy = p3[1] - p0[1];
    let cross = ux * vy - uy * vx;
    if cross.abs() < 1e-6 {
        return None;
    }
    // Mirrored block reference (negative determinant): flip local +X so winding stays CCW.
    if cross < 0.0 {
        origin = p1;
        ux = p0[0] - p1[0];
        uy = p0[1] - p1[1];
    }
    let width = ux.hypot(uy);
    let height = vx.hypot(vy);
    if !(width.is_finite() && height.is_finite() && width > 1e-3 && height > 1e-3) {
        return None;
    }
    let mut rotation = uy.atan2(ux);
    if rotation.abs() < 1e-6 {
        rotation = 0.0;
    }
    Some(DetectedFrame {
        handle,
        origin,
        width,
        height,
        rotation,
        label: String::new(),
        source_name,
        attributes,
        enabled: true,
    })
}

fn closed_lwpolyline_points(pl: &LwPolyline) -> Option<Vec<[f64; 2]>> {
    if pl.vertices.len() < 4 {
        return None;
    }
    if pl.vertices.iter().any(|v| v.bulge.abs() > 1e-4) {
        return None;
    }
    let closed_by_vertex = pl.vertices.len() >= 5 && {
        let first = pl.vertices.first()?.location;
        let last = pl.vertices.last()?.location;
        (first.x - last.x).hypot(first.y - last.y) <= 1e-4
    };
    if !pl.is_closed && !closed_by_vertex {
        return None;
    }
    Some(
        pl.vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect(),
    )
}

fn closed_polyline2d_points(pl: &Polyline2D) -> Option<Vec<[f64; 2]>> {
    if pl.vertices.len() < 4 {
        return None;
    }
    if pl.vertices.iter().any(|v| v.bulge.abs() > 1e-4) {
        return None;
    }
    let closed_by_vertex = pl.vertices.len() >= 5 && {
        let first = &pl.vertices.first()?.location;
        let last = &pl.vertices.last()?.location;
        (first.x - last.x).hypot(first.y - last.y) <= 1e-4
    };
    if !pl.is_closed() && !closed_by_vertex {
        return None;
    }
    Some(
        pl.vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect(),
    )
}

fn frame_from_polygon(
    handle: Handle,
    raw_pts: &[[f64; 2]],
    xform: Affine2D,
    source_name: String,
) -> Option<DetectedFrame> {
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(raw_pts.len());
    for &[x, y] in raw_pts {
        let p = xform.apply(x, y);
        if !(p[0].is_finite() && p[1].is_finite()) {
            return None;
        }
        if pts
            .last()
            .is_none_or(|prev| (prev[0] - p[0]).hypot(prev[1] - p[1]) > 1e-4)
        {
            pts.push(p);
        }
    }
    if pts.len() > 1 {
        let first = pts[0];
        let last = *pts.last()?;
        if (first[0] - last[0]).hypot(first[1] - last[1]) <= 1e-4 {
            pts.pop();
        }
    }
    if pts.len() != 4 {
        return None;
    }
    // Check signed area and ensure CCW order.
    let area2: f64 = (0..4)
        .map(|i| {
            let a = pts[i];
            let b = pts[(i + 1) % 4];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area2.abs() < 1e-6 {
        return None;
    }
    if area2 < 0.0 {
        pts.reverse();
    }
    // Verify opposite sides match and adjacent sides are perpendicular.
    let mut lengths = [0.0_f64; 4];
    let mut dirs = [[0.0_f64; 2]; 4];
    for i in 0..4 {
        let a = pts[i];
        let b = pts[(i + 1) % 4];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len <= 1e-3 {
            return None;
        }
        lengths[i] = len;
        dirs[i] = [dx / len, dy / len];
    }
    if (lengths[0] - lengths[2]).abs() > 0.01 * lengths[0].max(lengths[2])
        || (lengths[1] - lengths[3]).abs() > 0.01 * lengths[1].max(lengths[3])
    {
        return None;
    }
    for i in 0..4 {
        let j = (i + 1) % 4;
        let dot = dirs[i][0] * dirs[j][0] + dirs[i][1] * dirs[j][1];
        if dot.abs() > 0.02 {
            return None;
        }
    }
    // Choose canonical local +X edge whose angle is closest to 0° (so upright
    // portrait and landscape rectangles both get rotation = 0).
    let best = (0..4)
        .min_by(|&a, &b| {
            let ang_a = dirs[a][1].atan2(dirs[a][0]).abs();
            let ang_b = dirs[b][1].atan2(dirs[b][0]).abs();
            ang_a.total_cmp(&ang_b)
        })
        .unwrap_or(0);
    let p0 = pts[best];
    let p1 = pts[(best + 1) % 4];
    let p3 = pts[(best + 3) % 4];
    frame_from_axes(handle, p0, p1, p3, source_name, BTreeMap::new())
}

/// Detect closed rectangles formed by 4 separate `LINE` segments on a layer.
/// Uses scale-invariant spatial clustering of endpoints so tiny gaps/tolerances
/// still close cleanly.
fn detect_4line_rectangles(
    segments: &[([f64; 2], [f64; 2], Handle)],
    layer_name: &str,
) -> Vec<(DetectedFrame, [Handle; 4])> {
    let mut lengths: Vec<f64> = segments
        .iter()
        .map(|(a, b, _)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .filter(|&l| l > 1e-3 && l.is_finite())
        .collect();
    if lengths.len() < 4 {
        return Vec::new();
    }
    let med = median_of(&mut lengths);
    let tol = (med * 0.005).clamp(1e-4, 0.25);

    let mut verts: Vec<[f64; 2]> = Vec::new();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut get_or_insert = |pt: [f64; 2]| -> usize {
        let gx = (pt[0] / tol).floor() as i64;
        let gy = (pt[1] / tol).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(bucket) = grid.get(&(gx + dx, gy + dy)) {
                    for &vid in bucket {
                        let v = verts[vid];
                        if (pt[0] - v[0]).hypot(pt[1] - v[1]) <= tol {
                            return vid;
                        }
                    }
                }
            }
        }
        let vid = verts.len();
        verts.push(pt);
        grid.entry((gx, gy)).or_default().push(vid);
        vid
    };

    let mut edges: HashMap<(usize, usize), Handle> = HashMap::new();
    let mut adj: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b, handle) in segments {
        if (b[0] - a[0]).hypot(b[1] - a[1]) <= 1e-3 {
            continue;
        }
        let u = get_or_insert(a);
        let v = get_or_insert(b);
        if u == v {
            continue;
        }
        let key = if u < v { (u, v) } else { (v, u) };
        if edges.insert(key, handle).is_none() {
            adj.entry(u).or_default().push(v);
            adj.entry(v).or_default().push(u);
        }
    }

    let mut seen_cycles: HashSet<[usize; 4]> = HashSet::new();
    let mut out = Vec::new();

    for (&(u, v), &h_uv) in &edges {
        let Some(adj_u) = adj.get(&u) else { continue };
        let Some(adj_v) = adj.get(&v) else { continue };
        if adj_u.len() > 64 || adj_v.len() > 64 {
            continue;
        }
        let pu = verts[u];
        let pv = verts[v];
        let ux = pv[0] - pu[0];
        let uy = pv[1] - pu[1];
        let lu = ux.hypot(uy);
        if lu <= 1e-3 {
            continue;
        }
        for &w in adj_u {
            if w == v {
                continue;
            }
            let pw = verts[w];
            let wx = pw[0] - pu[0];
            let wy = pw[1] - pu[1];
            let lw = wx.hypot(wy);
            if lw <= 1e-3 {
                continue;
            }
            let dot = (ux * wx + uy * wy) / (lu * lw);
            if dot.abs() > 0.02 {
                continue;
            }
            for &z in adj_v {
                if z == u || z == w {
                    continue;
                }
                let wz_key = if w < z { (w, z) } else { (z, w) };
                let Some(&h_wz) = edges.get(&wz_key) else {
                    continue;
                };
                let mut cycle = [u, v, w, z];
                cycle.sort_unstable();
                if !seen_cycles.insert(cycle) {
                    continue;
                }
                let pz = verts[z];
                let zx = pz[0] - pv[0];
                let zy = pz[1] - pv[1];
                let lz = zx.hypot(zy);
                if (lw - lz).abs() > 0.01 * lw.max(lz) {
                    continue;
                }
                let uw_key = if u < w { (u, w) } else { (w, u) };
                let vz_key = if v < z { (v, z) } else { (z, v) };
                let h_uw = edges[&uw_key];
                let h_vz = edges[&vz_key];
                if let Some(frame) = frame_from_polygon(
                    h_uv,
                    &[pu, pv, pz, pw],
                    Affine2D::IDENTITY,
                    layer_name.to_string(),
                ) {
                    out.push((frame, [h_uv, h_vz, h_wz, h_uw]));
                }
            }
        }
    }
    out
}

/// Suppress inner margin borders (e.g. a 5 mm inset border inside an outer
/// sheet rectangle) so each sheet produces one frame instead of two.
fn suppress_inner_margin_frames(mut frames: Vec<DetectedFrame>) -> Vec<DetectedFrame> {
    frames.sort_by(|a, b| (b.width * b.height).total_cmp(&(a.width * a.height)));
    let mut kept: Vec<DetectedFrame> = Vec::with_capacity(frames.len());
    for candidate in frames {
        let c_area = candidate.width * candidate.height;
        let c_corners = candidate.corners();
        let inside_outer = kept.iter().any(|outer| {
            let o_area = outer.width * outer.height;
            if c_area >= o_area * 0.995 || c_area < o_area * 0.55 {
                return false;
            }
            let tol = 0.01 * outer.width.min(outer.height);
            let (sin, cos) = outer.rotation.sin_cos();
            c_corners.iter().all(|&[cx, cy]| {
                let dx = cx - outer.origin[0];
                let dy = cy - outer.origin[1];
                let lx = dx * cos + dy * sin;
                let ly = -dx * sin + dy * cos;
                lx >= -tol && lx <= outer.width + tol && ly >= -tol && ly <= outer.height + tol
            })
        });
        if !inside_outer {
            kept.push(candidate);
        }
    }
    kept
}

/// Orientation-agnostic ±5% size match against a picked sample rectangle.
fn matches_sample_size(frame: &DetectedFrame, target: [f64; 2]) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= 0.05 * a.max(b).max(1e-6);
    (close(frame.width, target[0]) && close(frame.height, target[1]))
        || (close(frame.width, target[1]) && close(frame.height, target[0]))
}

fn deduplicate_frames(frames: Vec<DetectedFrame>) -> Vec<DetectedFrame> {
    let mut kept: Vec<DetectedFrame> = Vec::with_capacity(frames.len());
    for candidate in frames {
        let c_center = candidate.center();
        let is_dup = kept.iter().any(|existing| {
            let e_center = existing.center();
            let dist = (c_center[0] - e_center[0]).hypot(c_center[1] - e_center[1]);
            let tol = 0.02 * existing.width.min(existing.height).max(1.0);
            if dist > tol {
                return false;
            }
            let same_orient = (existing.width - candidate.width).abs()
                <= 0.02 * existing.width.max(candidate.width)
                && (existing.height - candidate.height).abs()
                    <= 0.02 * existing.height.max(candidate.height);
            let swapped_orient = (existing.width - candidate.height).abs()
                <= 0.02 * existing.width.max(candidate.height)
                && (existing.height - candidate.width).abs()
                    <= 0.02 * existing.height.max(candidate.width);
            same_orient || swapped_orient
        });
        if !is_dup {
            kept.push(candidate);
        }
    }
    kept
}

fn median_of(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Sort `frames` in place according to `order`.
pub fn sort_frames(frames: &mut [DetectedFrame], order: FrameSortOrder, sort_attribute: &str) {
    if frames.len() <= 1 || order == FrameSortOrder::Manual {
        return;
    }
    match order {
        FrameSortOrder::LeftToRightTopToBottom => sort_lr_tb(frames),
        FrameSortOrder::TopToBottomLeftToRight => sort_tb_lr(frames),
        FrameSortOrder::ByAttribute => {
            let tag = sort_attribute.trim().to_ascii_uppercase();
            if tag.is_empty() {
                sort_lr_tb(frames);
                return;
            }
            // Pre-sort spatially so untagged or tied frames keep LR-TB order.
            sort_lr_tb(frames);
            frames.sort_by(|a, b| {
                match (a.attributes.get(&tag), b.attributes.get(&tag)) {
                    (Some(va), Some(vb)) => natural_cmp(va, vb),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                }
            });
        }
        FrameSortOrder::Manual => {}
    }
}

fn sort_lr_tb(frames: &mut [DetectedFrame]) {
    let mut heights: Vec<f64> = frames.iter().map(|f| f.height).collect();
    let row_tol = (median_of(&mut heights) * 0.5).max(1e-3);
    frames.sort_by(|a, b| b.center()[1].total_cmp(&a.center()[1]));
    let mut start = 0;
    while start < frames.len() {
        let mut sum_y = frames[start].center()[1];
        let mut end = start + 1;
        while end < frames.len() {
            let avg_y = sum_y / (end - start) as f64;
            let cy = frames[end].center()[1];
            if (avg_y - cy).abs() <= row_tol {
                sum_y += cy;
                end += 1;
            } else {
                break;
            }
        }
        frames[start..end].sort_by(|a, b| a.center()[0].total_cmp(&b.center()[0]));
        start = end;
    }
}

fn sort_tb_lr(frames: &mut [DetectedFrame]) {
    let mut widths: Vec<f64> = frames.iter().map(|f| f.width).collect();
    let col_tol = (median_of(&mut widths) * 0.5).max(1e-3);
    frames.sort_by(|a, b| a.center()[0].total_cmp(&b.center()[0]));
    let mut start = 0;
    while start < frames.len() {
        let mut sum_x = frames[start].center()[0];
        let mut end = start + 1;
        while end < frames.len() {
            let avg_x = sum_x / (end - start) as f64;
            let cx = frames[end].center()[0];
            if (cx - avg_x).abs() <= col_tol {
                sum_x += cx;
                end += 1;
            } else {
                break;
            }
        }
        frames[start..end].sort_by(|a, b| b.center()[1].total_cmp(&a.center()[1]));
        start = end;
    }
}

/// Natural alphanumeric comparison so `"A-2"` orders before `"A-10"`.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&d) = ia.peek() {
                    if d.is_ascii_digit() {
                        na.push(d);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&d) = ib.peek() {
                    if d.is_ascii_digit() {
                        nb.push(d);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let cmp = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
            (Some(ca), Some(cb)) => {
                let cmp = ca
                    .to_ascii_lowercase()
                    .cmp(&cb.to_ascii_lowercase())
                    .then_with(|| ca.cmp(&cb));
                if cmp != Ordering::Equal {
                    return cmp;
                }
                ia.next();
                ib.next();
            }
        }
    }
}

const PREFERRED_LABEL_TAGS: &[&str] = &[
    "SHEET",
    "SHEET_NO",
    "SHEETNO",
    "DWG_NO",
    "DWGNO",
    "NUMBER",
    "NO",
    "PAFTA",
    "PAFTA_NO",
    "TITLE",
];

/// Populate human-readable sheet labels on `frames` from attributes or 1-based page numbers.
pub fn refresh_frame_labels(frames: &mut [DetectedFrame], preferred_tag: &str) {
    let pad = if frames.len() >= 100 { 3 } else { 2 };
    let custom = preferred_tag.trim().to_ascii_uppercase();
    for (idx, frame) in frames.iter_mut().enumerate() {
        let mut label = if !custom.is_empty() {
            frame.attributes.get(&custom).cloned()
        } else {
            None
        };
        if label.is_none() {
            for tag in PREFERRED_LABEL_TAGS {
                if let Some(val) = frame.attributes.get(*tag) {
                    label = Some(val.clone());
                    break;
                }
            }
        }
        frame.label = label.unwrap_or_else(|| format!("Sheet {:0width$}", idx + 1, width = pad));
    }
}

fn sanitize_pdf_stem(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "sheet".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Produce unique `.pdf` file names from sheet labels without overwriting collisions.
pub fn unique_pdf_file_names(labels: &[String]) -> Vec<String> {
    unique_file_names(labels, "pdf")
}

/// A file name for each label, with the extension `ext`. No two are the same
/// file, also where the system takes `A` and `a` for one name.
pub fn unique_file_names(labels: &[String], ext: &str) -> Vec<String> {
    let mut used = HashSet::<String>::new();
    let mut out = Vec::with_capacity(labels.len());
    for label in labels {
        let stem = sanitize_pdf_stem(label);
        let mut candidate = format!("{stem}.{ext}");
        let mut suffix = 2usize;
        while !used.insert(candidate.to_lowercase()) {
            candidate = format!("{stem}-{suffix}.{ext}");
            suffix += 1;
        }
        out.push(candidate);
    }
    out
}

/// Build canvas preview outlines + page number glyphs for detected frames.
pub fn preview_wires_for_frames(
    frames: &[DetectedFrame],
    focused: Option<usize>,
) -> Vec<WireModel> {
    let mut wires = Vec::new();
    for (idx, frame) in frames.iter().enumerate() {
        let is_focused = focused == Some(idx);
        let color = if is_focused {
            [1.0, 0.72, 0.1, 1.0]
        } else if frame.enabled {
            [0.0, 0.85, 1.0, 0.95]
        } else {
            [0.5, 0.5, 0.55, 0.55]
        };
        let corners = frame.corners();
        let pts = vec![
            [corners[0][0], corners[0][1], 0.0],
            [corners[1][0], corners[1][1], 0.0],
            [corners[2][0], corners[2][1], 0.0],
            [corners[3][0], corners[3][1], 0.0],
            [corners[0][0], corners[0][1], 0.0],
        ];
        let mut outline = WireModel::solid_f64(PREVIEW_WIRE_NAME.to_string(), pts, color, false);
        outline.line_weight_px = if is_focused {
            3.5
        } else if frame.enabled {
            2.5
        } else {
            1.5
        };
        wires.push(outline);

        if is_focused {
            let (sin, cos) = frame.rotation.sin_cos();
            let inset = (frame.width.min(frame.height) * 0.015).max(1e-3);
            if frame.width > inset * 2.0 && frame.height > inset * 2.0 {
                let map = |lx: f64, ly: f64| {
                    [
                        frame.origin[0] + cos * lx - sin * ly,
                        frame.origin[1] + sin * lx + cos * ly,
                        0.0,
                    ]
                };
                let inner = vec![
                    map(inset, inset),
                    map(frame.width - inset, inset),
                    map(frame.width - inset, frame.height - inset),
                    map(inset, frame.height - inset),
                    map(inset, inset),
                ];
                let mut inner_wire =
                    WireModel::solid_f64(PREVIEW_WIRE_NAME.to_string(), inner, color, false);
                inner_wire.line_weight_px = 2.0;
                wires.push(inner_wire);
            }
        }

        if frame.enabled || is_focused {
            let text_h = (frame.width.min(frame.height) * 0.07).max(1e-2);
            let char_w = text_h * 0.55;
            let gap = text_h * 0.22;
            let (sin, cos) = frame.rotation.sin_cos();
            let base_lx = text_h * 0.45;
            let base_ly = (frame.height - text_h * 1.45).max(text_h * 0.25);
            let label = (idx + 1).to_string();
            for (ci, ch) in label.chars().enumerate() {
                let ox = base_lx + ci as f64 * (char_w + gap);
                for stroke in digit_strokes(ch) {
                    let pts: Vec<[f64; 3]> = stroke
                        .iter()
                        .map(|&(sx, sy)| {
                            let lx = ox + sx * char_w;
                            let ly = base_ly + sy * text_h;
                            [
                                frame.origin[0] + cos * lx - sin * ly,
                                frame.origin[1] + sin * lx + cos * ly,
                                0.0,
                            ]
                        })
                        .collect();
                    let mut w =
                        WireModel::solid_f64(PREVIEW_WIRE_NAME.to_string(), pts, color, false);
                    w.line_weight_px = if is_focused { 3.0 } else { 2.0 };
                    wires.push(w);
                }
            }
        }
    }
    wires
}

fn digit_strokes(ch: char) -> &'static [&'static [(f64, f64)]] {
    match ch {
        '0' => &[&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]],
        '1' => &[&[(0.25, 0.8), (0.55, 1.0), (0.55, 0.0)], &[(0.2, 0.0), (0.9, 0.0)]],
        '2' => &[&[(0.0, 0.85), (0.2, 1.0), (0.8, 1.0), (1.0, 0.8), (1.0, 0.55), (0.0, 0.0), (1.0, 0.0)]],
        '3' => &[
            &[(0.0, 0.9), (0.2, 1.0), (0.8, 1.0), (1.0, 0.8), (1.0, 0.6), (0.35, 0.52)],
            &[(0.35, 0.52), (1.0, 0.42), (1.0, 0.15), (0.8, 0.0), (0.2, 0.0), (0.0, 0.12)],
        ],
        '4' => &[&[(0.8, 0.0), (0.8, 1.0), (0.0, 0.32), (1.0, 0.32)]],
        '5' => &[&[(1.0, 1.0), (0.0, 1.0), (0.0, 0.55), (0.85, 0.55), (1.0, 0.4), (1.0, 0.15), (0.8, 0.0), (0.0, 0.0)]],
        '6' => &[&[(0.9, 1.0), (0.2, 1.0), (0.0, 0.8), (0.0, 0.15), (0.2, 0.0), (0.85, 0.0), (1.0, 0.15), (1.0, 0.45), (0.8, 0.55), (0.0, 0.55)]],
        '7' => &[&[(0.0, 1.0), (1.0, 1.0), (0.35, 0.0)]],
        '8' => &[
            &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)],
            &[(0.0, 0.52), (1.0, 0.52)],
        ],
        '9' => &[&[(0.1, 0.0), (0.8, 0.0), (1.0, 0.2), (1.0, 0.85), (0.8, 1.0), (0.15, 1.0), (0.0, 0.85), (0.0, 0.55), (0.2, 0.45), (1.0, 0.45)]],
        _ => &[],
    }
}

/// Interactive single-entity pick command launched from MultiPlot's
/// "Pick Frame from Drawing..." button.
pub struct MultiPlotFramePickCommand;

impl CadCommand for MultiPlotFramePickCommand {
    fn name(&self) -> &'static str {
        "MULTIPLOT"
    }

    fn prompt(&self) -> String {
        t!("MULTIPLOT  Select a sample frame (block, polyline, or border line):").into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            CmdResult::NeedPoint
        } else {
            CmdResult::Request(HostRequest::MultiPlotFramePick(Some(handle)))
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::MultiPlotFramePick(None))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::MultiPlotFramePick(None))
    }

    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn EntityPickOptions> {
        Some(self)
    }
}

impl EntityPickOptions for MultiPlotFramePickCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }

    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

/// Interactive two-corner window pick command launched from MultiPlot's
/// "+ Add Window..." button so users can add arbitrary manual regions.
pub struct MultiPlotWindowPickCommand {
    p1: Option<DVec3>,
    pub twist: f64,
}

impl MultiPlotWindowPickCommand {
    pub fn new(twist: f64) -> Self {
        Self { p1: None, twist }
    }
}

impl CadCommand for MultiPlotWindowPickCommand {
    fn name(&self) -> &'static str {
        "MULTIPLOT"
    }

    fn prompt(&self) -> String {
        if self.p1.is_none() {
            t!("MULTIPLOT  Specify first corner of frame window:").into_owned()
        } else {
            t!("MULTIPLOT  Specify opposite corner:").into_owned()
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.p1 {
            None => {
                self.p1 = Some(pt);
                CmdResult::NeedPoint
            }
            Some(p1) => CmdResult::Request(HostRequest::MultiPlotWindowPick(Some((p1, pt)))),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::MultiPlotWindowPick(None))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::MultiPlotWindowPick(None))
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let p1 = self.p1?;
        let axis = DVec3::new(self.twist.cos(), self.twist.sin(), 0.0);
        let along = (pt - p1).dot(axis);
        let c1 = p1 + axis * along;
        let c2 = pt - axis * along;
        let mut wire = WireModel::solid_f64(
            "multiplot_window_pick_preview".to_string(),
            vec![
                [p1.x, p1.y, p1.z],
                [c1.x, c1.y, p1.z],
                [pt.x, pt.y, pt.z],
                [c2.x, c2.y, pt.z],
                [p1.x, p1.y, p1.z],
            ],
            WireModel::CYAN,
            false,
        );
        wire.line_weight_px = 1.5;
        Some(wire)
    }

    fn drag_selection(&self) -> Option<&dyn DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn DragSelection> {
        Some(self)
    }
}

impl DragSelection for MultiPlotWindowPickCommand {
    fn window_corner_pick(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{AttributeEntity, Block, BlockEnd, LwPolyline, LwVertex, Polyline2D, Vertex2D};
    use document::tables::{BlockRecord, Layer};
    use document::types::Vector2;

    fn add_rect_block(doc: &mut Document, name: &str, w: f64, h: f64) {
        let mut record = BlockRecord::new(name);
        let block = Block::new(name, Vector3::ZERO);
        let block_h = doc.add_entity(EntityType::Block(Box::new(block))).unwrap();
        record.block_entity_handle = block_h;
        let mut rect = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(w, 0.0),
            Vector2::new(w, h),
            Vector2::new(0.0, h),
        ]);
        rect.is_closed = true;
        let rect_h = doc.add_entity(EntityType::LwPolyline(rect)).unwrap();
        record.entity_handles.push(rect_h);
        let end_h = doc.add_entity(EntityType::BlockEnd(BlockEnd::default())).unwrap();
        record.block_end_handle = end_h;
        doc.block_records.add(record).unwrap();
    }

    fn insert_frame(
        doc: &mut Document,
        block_name: &str,
        x: f64,
        y: f64,
        rot_deg: f64,
        attrs: &[(&str, &str)],
    ) -> Handle {
        let mut ins = Insert::new(block_name, Vector3::new(x, y, 0.0));
        ins.rotation = rot_deg.to_radians();
        for (tag, val) in attrs {
            let a = AttributeEntity {
                tag: (*tag).to_string(),
                value: (*val).to_string(),
                ..AttributeEntity::default()
            };
            ins.attributes.push(a);
        }
        doc.add_entity(EntityType::Insert(Box::new(ins))).unwrap()
    }

    #[test]
    fn block_detection_handles_rotation_mirror_minsert_nesting_and_dedup() {
        let mut doc = Document::new();
        add_rect_block(&mut doc, "A3_FRAME", 420.0, 297.0);

        // Two normal frames in a top row, one rotated 90 deg in second row.
        insert_frame(&mut doc, "A3_FRAME", 500.0, 500.0, 0.0, &[("SHEET", "S-10")]);
        insert_frame(&mut doc, "A3_FRAME", 0.0, 500.0, 0.0, &[("SHEET", "S-2")]);
        insert_frame(&mut doc, "A3_FRAME", 0.0, 0.0, 90.0, &[("SHEET", "S-1")]);

        // Duplicate overlapping frame at (0, 500) should be deduplicated.
        insert_frame(&mut doc, "A3_FRAME", 0.5, 500.5, 0.0, &[("SHEET", "DUP")]);

        // Mirrored frame at (1200, 0).
        let mut mirrored = Insert::new("A3_FRAME", Vector3::new(1200.0, 0.0, 0.0));
        mirrored.set_x_scale(-1.0);
        doc.add_entity(EntityType::Insert(Box::new(mirrored))).unwrap();

        // Nested frame inside a container block.
        let mut wrapper_rec = BlockRecord::new("WRAPPER");
        wrapper_rec.handle = Handle::new(0xDEAD);
        let wh = doc
            .add_entity(EntityType::Block(Box::new(Block::new("WRAPPER", Vector3::ZERO))))
            .unwrap();
        wrapper_rec.block_entity_handle = wh;
        let mut inner = Insert::new("A3_FRAME", Vector3::new(100.0, 0.0, 0.0));
        inner.rotation = 30.0_f64.to_radians();
        let ih = doc.add_entity(EntityType::Insert(Box::new(inner))).unwrap();
        wrapper_rec.entity_handles.push(ih);
        let eh = doc
            .add_entity(EntityType::BlockEnd(BlockEnd::default()))
            .unwrap();
        wrapper_rec.block_end_handle = eh;
        doc.block_records.add(wrapper_rec).unwrap();
        let wrapper_handle = doc.block_records.get("WRAPPER").unwrap().handle;
        doc.get_entity_mut(ih).unwrap().common_mut().owner_handle = wrapper_handle;
        insert_frame(&mut doc, "WRAPPER", 1800.0, 0.0, 0.0, &[]);

        let frames = detect_model_space_frames(
            &doc,
            &ScanOptions {
                mode: FrameDetectMode::Block,
                target_name: "a3_frame".to_string(),
                include_nested: true,
                sort_order: FrameSortOrder::LeftToRightTopToBottom,
                sort_attribute: String::new(),
                sample_size: None,
            },
        );
        // Expected: (0,500), (500,500), (0,0)@90deg, mirrored(1200,0), nested(1900,0)@30deg -> 5 frames.
        assert_eq!(
            frames.len(),
            5,
            "deduped 5 frames, got {}: {:?}",
            frames.len(),
            frames
                .iter()
                .map(|f| (f.origin, f.label.as_str()))
                .collect::<Vec<_>>()
        );
        assert_eq!(frames[0].label, "S-2");
        assert_eq!(frames[1].label, "S-10");

        // Sort by attribute with natural numeric ordering: S-1 < S-2 < S-10.
        let mut by_attr = frames.clone();
        sort_frames(&mut by_attr, FrameSortOrder::ByAttribute, "SHEET");
        assert_eq!(
            by_attr.iter().take(3).map(|f| f.label.as_str()).collect::<Vec<_>>(),
            vec!["S-1", "S-2", "S-10"]
        );

        // Verify turned_window math on the 30-degree rotated nested frame.
        let rotated = frames
            .iter()
            .find(|f| (f.rotation.to_degrees() - 30.0).abs() < 1e-3)
            .expect("30 deg frame");
        let (x0, y0, x1, y1) = rotated.turned_window();
        assert!((x1 - x0 - 420.0).abs() < 1e-4);
        assert!((y1 - y0 - 297.0).abs() < 1e-4);
    }

    #[test]
    fn layer_detection_accepts_rotated_rectangles_and_rejects_invalid_shapes() {
        let mut doc = Document::new();
        doc.layers.add(Layer::new("FRAME_PRINTS")).unwrap();

        let make_lw = |pts: &[[f64; 2]], closed: bool, bulge: f64| {
            let mut pl = LwPolyline {
                is_closed: closed,
                vertices: pts
                    .iter()
                    .map(|&[x, y]| LwVertex::with_bulge(Vector2::new(x, y), bulge))
                    .collect(),
                ..Default::default()
            };
            pl.common.layer = "FRAME_PRINTS".to_string();
            pl
        };

        // Valid axis-aligned rectangle.
        doc.add_entity(EntityType::LwPolyline(make_lw(
            &[[0.0, 0.0], [297.0, 0.0], [297.0, 210.0], [0.0, 210.0]],
            true,
            0.0,
        )))
        .unwrap();

        // Valid 45-degree rotated Polyline2D rectangle.
        let c = 45.0_f64.to_radians().cos();
        let s = 45.0_f64.to_radians().sin();
        let rot = |lx: f64, ly: f64| Vector3::new(500.0 + c * lx - s * ly, s * lx + c * ly, 0.0);
        let mut p2d = Polyline2D::new();
        for p in [rot(0.0, 0.0), rot(420.0, 0.0), rot(420.0, 297.0), rot(0.0, 297.0)] {
            p2d.vertices.push(Vertex2D::new(p));
        }
        p2d.close();
        p2d.common.layer = "FRAME_PRINTS".to_string();
        doc.add_entity(EntityType::Polyline2D(Box::new(p2d))).unwrap();

        // Invalid: open polyline.
        doc.add_entity(EntityType::LwPolyline(make_lw(
            &[[1000.0, 0.0], [1200.0, 0.0], [1200.0, 100.0], [1000.0, 100.0]],
            false,
            0.0,
        )))
        .unwrap();

        // Invalid: non-rectangular trapezoid.
        doc.add_entity(EntityType::LwPolyline(make_lw(
            &[[2000.0, 0.0], [2200.0, 0.0], [2150.0, 100.0], [2000.0, 100.0]],
            true,
            0.0,
        )))
        .unwrap();

        // Invalid: bulged arc segment.
        doc.add_entity(EntityType::LwPolyline(make_lw(
            &[[3000.0, 0.0], [3200.0, 0.0], [3200.0, 100.0], [3000.0, 100.0]],
            true,
            0.5,
        )))
        .unwrap();

        // Invalid: different layer.
        let mut other = make_lw(&[[4000.0, 0.0], [4200.0, 0.0], [4200.0, 100.0], [4000.0, 100.0]], true, 0.0);
        other.common.layer = "0".to_string();
        doc.add_entity(EntityType::LwPolyline(other)).unwrap();

        let frames = detect_model_space_frames(
            &doc,
            &ScanOptions {
                mode: FrameDetectMode::Layer,
                target_name: "frame_prints".to_string(),
                include_nested: true,
                sort_order: FrameSortOrder::LeftToRightTopToBottom,
                sort_attribute: String::new(),
                sample_size: None,
            },
        );
        assert_eq!(frames.len(), 2);
        assert!(frames.iter().any(|f| (f.width - 297.0).abs() < 1e-3 && f.rotation == 0.0));
        assert!(frames
            .iter()
            .any(|f| (f.rotation.to_degrees().abs() - 45.0).abs() < 1e-2));
    }

    #[test]
    fn unique_pdf_file_names_disambiguates_duplicates() {
        let names = unique_pdf_file_names(&[
            "A-01".to_string(),
            "A/02".to_string(),
            "A-01".to_string(),
            "a-01".to_string(),
        ]);
        assert_eq!(names, vec!["A-01.pdf", "A_02.pdf", "A-01-2.pdf", "a-01-3.pdf"]);
    }

    #[test]
    fn unique_file_names_are_valid_and_different() {
        let labels = ["Plan_A/B", "Plan_A:B", "plan_a_b", "Plan_End.", "É", "é"].map(String::from);
        let names = unique_file_names(&labels, "dwg");
        let expected = [
            "Plan_A_B.dwg",
            "Plan_A_B-2.dwg",
            "plan_a_b-3.dwg",
            "Plan_End.dwg",
            "É.dwg",
            "é-2.dwg",
        ];
        assert_eq!(names, expected);
    }

    #[test]
    fn block_with_nonzero_base_point_places_origin_correctly() {
        let mut doc = Document::new();
        let mut record = BlockRecord::new("OFFSET_FRAME");
        let base = Vector3::new(100.0, 50.0, 0.0);
        let bh = doc
            .add_entity(EntityType::Block(Box::new(Block::new("OFFSET_FRAME", base))))
            .unwrap();
        record.block_entity_handle = bh;
        let mut lw = LwPolyline::new();
        for (x, y) in [(100.0, 50.0), (520.0, 50.0), (520.0, 347.0), (100.0, 347.0)] {
            lw.vertices.push(LwVertex::new(Vector2::new(x, y)));
        }
        lw.is_closed = true;
        let lwh = doc.add_entity(EntityType::LwPolyline(lw)).unwrap();
        record.entity_handles.push(lwh);
        let eb = doc
            .add_entity(EntityType::BlockEnd(BlockEnd::new()))
            .unwrap();
        record.block_end_handle = eb;
        doc.block_records.add(record).unwrap();

        let ins = Insert::new("OFFSET_FRAME", Vector3::ZERO);
        doc.add_entity(EntityType::Insert(Box::new(ins))).unwrap();

        let frames = detect_model_space_frames(
            &doc,
            &ScanOptions {
                mode: FrameDetectMode::Block,
                target_name: "OFFSET_FRAME".to_string(),
                include_nested: true,
                sort_order: FrameSortOrder::LeftToRightTopToBottom,
                sort_attribute: String::new(),
                sample_size: None,
            },
        );
        assert_eq!(frames.len(), 1);
        assert!((frames[0].origin[0] - 0.0).abs() < 1e-6);
        assert!((frames[0].origin[1] - 0.0).abs() < 1e-6);
        assert!((frames[0].width - 420.0).abs() < 1e-6);
        assert!((frames[0].height - 297.0).abs() < 1e-6);
    }

    fn add_line_seg(doc: &mut Document, layer: &str, x1: f64, y1: f64, x2: f64, y2: f64) -> Handle {
        let mut line = document::entities::Line::new();
        line.start = Vector3::new(x1, y1, 0.0);
        line.end = Vector3::new(x2, y2, 0.0);
        line.common.layer = layer.to_string();
        doc.add_entity(EntityType::Line(line)).unwrap()
    }

    fn add_line_rect(
        doc: &mut Document,
        layer: &str,
        x0: f64,
        y0: f64,
        w: f64,
        h: f64,
        rot_deg: f64,
    ) -> [Handle; 4] {
        let (sin, cos) = rot_deg.to_radians().sin_cos();
        let pt = |lx: f64, ly: f64| (x0 + cos * lx - sin * ly, y0 + sin * lx + cos * ly);
        let p0 = pt(0.0, 0.0);
        let p1 = pt(w, 0.0);
        let p2 = pt(w, h);
        let p3 = pt(0.0, h);
        [
            add_line_seg(doc, layer, p0.0, p0.1, p1.0, p1.1),
            add_line_seg(doc, layer, p1.0, p1.1, p2.0, p2.1),
            add_line_seg(doc, layer, p2.0, p2.1, p3.0, p3.1),
            add_line_seg(doc, layer, p3.0, p3.1, p0.0, p0.1),
        ]
    }

    #[test]
    fn layer_4line_detection_suppresses_inner_margin_and_filters_by_sample_size() {
        let mut doc = Document::new();
        doc.layers.add(Layer::new("Caddy_1")).unwrap();

        // Outer A4 portrait (210x297) + inner 5mm margin (200x287) as 4 LINEs each.
        let sheet1_edges = add_line_rect(&mut doc, "Caddy_1", 0.0, 0.0, 210.0, 297.0, 0.0);
        add_line_rect(&mut doc, "Caddy_1", 5.0, 5.0, 200.0, 287.0, 0.0);

        // Landscape A4 rotated 30 deg (297x210) as 4 LINEs -> orientation-agnostic match.
        add_line_rect(&mut doc, "Caddy_1", 400.0, 0.0, 297.0, 210.0, 30.0);

        // Small title-block sub-box (50x20) on the same layer -> should be filtered out by sample_size.
        add_line_rect(&mut doc, "Caddy_1", 800.0, 0.0, 50.0, 20.0, 0.0);

        // Inspect one edge of sheet 1: must return Layer "Caddy_1" with ~210x297 size.
        let picked = inspect_sample_entity(&doc, sheet1_edges[0], true).unwrap();
        let sample_size = match picked {
            SamplePickResult::Layer {
                layer_name,
                sample_size: Some(sz),
                matched_rect: true,
            } => {
                assert_eq!(layer_name, "Caddy_1");
                sz
            }
            other => panic!("expected Layer match, got {other:?}"),
        };

        // Without sample_size: outer sheet1 (inner suppressed), rotated sheet2, and small box -> 3.
        let all = detect_model_space_frames(
            &doc,
            &ScanOptions {
                mode: FrameDetectMode::Layer,
                target_name: "Caddy_1".to_string(),
                include_nested: true,
                sort_order: FrameSortOrder::LeftToRightTopToBottom,
                sort_attribute: String::new(),
                sample_size: None,
            },
        );
        assert_eq!(all.len(), 3);

        // With sample_size: only the 2 A4 sheets remain (portrait + rotated landscape).
        let filtered = detect_model_space_frames(
            &doc,
            &ScanOptions {
                mode: FrameDetectMode::Layer,
                target_name: "Caddy_1".to_string(),
                include_nested: true,
                sort_order: FrameSortOrder::LeftToRightTopToBottom,
                sort_attribute: String::new(),
                sample_size: Some(sample_size),
            },
        );
        assert_eq!(filtered.len(), 2);

        // Layer choices report 3 frames on Caddy_1 before size filter.
        let layer_choices = list_model_space_layer_choices(&doc, true);
        assert_eq!(layer_choices[0].name, "Caddy_1");
        assert_eq!(layer_choices[0].count, 3);
    }

    #[test]
    fn smart_block_choices_and_inspect_sample_entity_for_insert_and_poly() {
        let mut doc = Document::new();
        add_rect_block(&mut doc, "SMALL_PART", 10.0, 10.0);
        add_rect_block(&mut doc, "A3_BORDER", 420.0, 297.0);
        doc.layers.add(Layer::new("SHEETS")).unwrap();

        for i in 0..3 {
            insert_frame(&mut doc, "SMALL_PART", i as f64 * 20.0, 0.0, 0.0, &[]);
        }
        let border_h1 = insert_frame(&mut doc, "A3_BORDER", 0.0, 100.0, 0.0, &[]);
        insert_frame(&mut doc, "A3_BORDER", 500.0, 100.0, 0.0, &[]);

        // Single-use large block vs multi-use A3_BORDER: A3_BORDER has count>=2 and largest area -> first.
        let choices = list_model_space_block_choices(&doc);
        assert_eq!(choices[0].name, "A3_BORDER");
        assert_eq!(choices[0].count, 2);
        assert!(choices[0].label.contains("420×297"));

        let ins_pick = inspect_sample_entity(&doc, border_h1, true).unwrap();
        assert_eq!(
            ins_pick,
            SamplePickResult::Block {
                block_name: "A3_BORDER".to_string(),
            }
        );

        let mut pl = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(297.0, 0.0),
            Vector2::new(297.0, 210.0),
            Vector2::new(0.0, 210.0),
        ]);
        pl.is_closed = true;
        pl.common.layer = "SHEETS".to_string();
        let pl_h = doc.add_entity(EntityType::LwPolyline(pl)).unwrap();
        let pl_pick = inspect_sample_entity(&doc, pl_h, true).unwrap();
        match pl_pick {
            SamplePickResult::Layer {
                layer_name,
                sample_size: Some(sz),
                matched_rect: true,
            } => {
                assert_eq!(layer_name, "SHEETS");
                assert!((sz[0] - 297.0).abs() < 1e-6);
                assert!((sz[1] - 210.0).abs() < 1e-6);
            }
            other => panic!("expected Layer poly match, got {other:?}"),
        }
    }
}
