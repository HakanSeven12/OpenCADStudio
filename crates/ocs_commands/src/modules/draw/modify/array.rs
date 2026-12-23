// Array dropdown — ribbon definition + interactive commands.
//
// ARRAYRECT (AR):
//   Rectangular array: row/column counts and spacing collected via text input.
//   The defaults are a grid of 3 rows x 4 columns spaced 1.5 x the selection's
//   height and width, so no copy overlaps the source.
//   1. Row count → 2. Column count → 3. Row spacing → 4. Column spacing
//   → Returns BatchCopy with a grid of Translate transforms.
//
// ARRAYPATH:
//   Path array: copies placed along a curve/line, aligned to it. Measure
//   (the default) takes the distance between items, then how many of those
//   fit; Divide takes a count and spreads it over the whole path.
//
// ARRAYPOLAR:
//   Polar array: copies rotated around a center point by a total angle.
//   1. Center point → 2. Item count (text) → 3. Total angle in degrees (text)

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, EntityTransform, WorkingPlane};
use crate::modules::draw::defaults;

/// The Associative option button, labelled with its current state.
fn associative_option(on: bool) -> crate::command::CmdOption {
    crate::command::CmdOption {
        label: format!(
            "{}: {}",
            crate::t!("Associative"),
            crate::t!(if on { "Yes" } else { "No" })
        ),
        keyword: "AS".to_string(),
    }
}

/// Typed `AS` / `ASSOCIATIVE` flips the Associative option.
fn is_associative_keyword(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_uppercase().as_str(),
        "AS" | "ASSOCIATIVE" | "_AS"
    )
}

/// Associative arrays are built in world axes; a rotated working plane
/// falls back to plain copies.
fn world_plane(plane: WorkingPlane) -> bool {
    plane.x.abs_diff_eq(DVec3::X, 1e-12) && plane.z.abs_diff_eq(DVec3::Z, 1e-12)
}
use crate::modules::IconKind;
use crate::scene::model::wire_model::WireModel;

// ── Dropdown constants ─────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "array_type";
pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../../assets/icons/array_rect.svg"));

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    (
        "ARRAYRECT",
        "Rectangular Array",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/array_rect.svg")),
    ),
    (
        "ARRAYPATH",
        "Path Array",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/array_path.svg")),
    ),
    (
        "ARRAYPOLAR",
        "Polar Array",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/array_polar.svg")),
    ),
];

// ── Item limit ─────────────────────────────────────────────────────────────

pub fn array_limit_error() -> CmdResult {
    CmdResult::ReportError(
        crate::tf!("Array size exceeds the limit of {} items.", MAX_ARRAY_ITEMS).into_owned(),
    )
}

/// A typed count of items, rows, columns or levels: a whole number, so
/// arithmetic works (`2*4`) and `2.5` is refused.
fn typed_count(text: &str) -> Option<u32> {
    crate::entities::common::parse_typed_count(text).and_then(|n| u32::try_from(n).ok())
}

/// The answer to a word that is not the count the prompt asks for. Only an
/// empty answer takes the default.
pub(super) fn count_error() -> CmdResult {
    CmdResult::ReportError(crate::t!("Requires a positive integer.").into_owned())
}

/// The same for a distance or an angle.
pub(super) fn number_error() -> CmdResult {
    CmdResult::ReportError(crate::t!("Not a numeric value").into_owned())
}

/// The angle between neighbours of a polar array. A full turn has as many
/// gaps as items; an open one ends on its last item and has one gap less.
fn polar_step(total_rad: f64, count: u32) -> f64 {
    let full = (total_rad.abs() - std::f64::consts::TAU).abs() < 1.0e-9;
    let gaps = if full { count } else { count.saturating_sub(1) };
    total_rad / f64::from(gaps.max(1))
}

// ── Rectangular Array ──────────────────────────────────────────────────────

/// Spacing offered when the selection has no extent to measure (a point).
const FALLBACK_SPACING: f64 = 100.0;

/// Default spacing is this multiple of the selection's size, which leaves a
/// gap of half a width (height) between neighbouring copies.
const SPACING_FACTOR: f64 = 1.5;

/// Default (row spacing, column spacing) for a selection `width` x `height`
/// in the working plane. A flat selection (a horizontal or vertical line)
/// borrows the spacing of its other side; a point gets [`FALLBACK_SPACING`].
pub fn default_rect_spacing(width: f64, height: f64) -> (f64, f64) {
    let usable = |v: f64| v.is_finite() && v > 1e-9;
    let col = usable(width).then(|| width * SPACING_FACTOR);
    let row = usable(height).then(|| height * SPACING_FACTOR);
    match (row, col) {
        (Some(r), Some(c)) => (r, c),
        (Some(r), None) => (r, r),
        (None, Some(c)) => (c, c),
        (None, None) => (FALLBACK_SPACING, FALLBACK_SPACING),
    }
}

/// Width and height of the wires in the working plane's axes.
fn selection_size(wires: &[WireModel], plane: WorkingPlane) -> (f64, f64) {
    let (mut min, mut max) = (
        glam::DVec2::splat(f64::INFINITY),
        glam::DVec2::splat(f64::NEG_INFINITY),
    );
    let mut take = |p: DVec3| {
        if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() {
            let l = plane.to_local(p);
            min = min.min(glam::DVec2::new(l.x, l.y));
            max = max.max(glam::DVec2::new(l.x, l.y));
        }
    };
    for w in wires {
        if w.points.is_empty() {
            let [x0, y0, x1, y1] = w.aabb;
            for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                take(DVec3::new(x as f64, y as f64, 0.0));
            }
            continue;
        }
        for (i, p) in w.points.iter().enumerate() {
            let low = w.points_low.get(i).unwrap_or([0.0; 3]);
            take(DVec3::new(
                p[0] as f64 + low[0] as f64,
                p[1] as f64 + low[1] as f64,
                p[2] as f64 + low[2] as f64,
            ));
        }
    }
    if min.x > max.x || min.y > max.y {
        (0.0, 0.0)
    } else {
        (max.x - min.x, max.y - min.y)
    }
}

#[derive(Debug, Clone, Copy)]
enum RectStep {
    Rows,
    Cols { rows: u32 },
    RowSp { rows: u32, cols: u32 },
    ColSp { rows: u32, cols: u32, row_sp: f64 },
}

pub struct ArrayRectCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: RectStep,
    default_rows: u32,
    default_cols: u32,
    default_row_sp: f64,
    default_col_sp: f64,
    associative: bool,
    plane: WorkingPlane,
    base_point: Option<DVec3>,
    awaiting_base: bool,
}

impl ArrayRectCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        let plane = WorkingPlane::default();
        let (size_w, size_h) = selection_size(&wire_models, plane);
        let (default_row_sp, default_col_sp) = default_rect_spacing(size_w, size_h);
        Self {
            handles,
            wire_models,
            step: RectStep::Rows,
            default_rows: (defaults::get_array_rows() as u32).clamp(1, MAX_ARRAY_ITEMS as u32),
            default_cols: (defaults::get_array_cols() as u32).clamp(1, MAX_ARRAY_ITEMS as u32),
            default_row_sp,
            default_col_sp,
            associative: defaults::get_array_assoc() != 0.0,
            plane,
            base_point: None,
            awaiting_base: false,
        }
    }

    /// Row/column offsets run along the active coordinate axes.
    fn build_transforms(
        rows: u32,
        cols: u32,
        row_sp: f64,
        col_sp: f64,
        plane: WorkingPlane,
    ) -> Vec<EntityTransform> {
        let mut t = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                if r == 0 && c == 0 {
                    continue;
                }
                t.push(EntityTransform::Translate(plane.vector_to_world(
                    DVec3::new(col_sp * c as f64, row_sp * r as f64, 0.0),
                )));
            }
        }
        t
    }
}

impl CadCommand for ArrayRectCommand {
    fn name(&self) -> &'static str {
        "ARRAYRECT"
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        vec![
            associative_option(self.associative),
            crate::command::CmdOption::new("Basepoint", "B"),
        ]
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
        let (w, h) = selection_size(&self.wire_models, plane);
        (self.default_row_sp, self.default_col_sp) = default_rect_spacing(w, h);
    }

    fn prompt(&self) -> String {
        match self.step {
            RectStep::Rows => {
                crate::tf!("ARRAYRECT  Enter row count <{}>:", self.default_rows).into_owned()
            }
            RectStep::Cols { rows } => crate::tf!(
                "ARRAYRECT  Enter column count <{}>  [{rows} rows]:",
                self.default_cols
            )
            .into_owned(),
            RectStep::RowSp { rows, cols } => crate::tf!(
                "ARRAYRECT  Row spacing <{}>  [{rows}×{cols}]:",
                crate::entities::prompt_values::length(self.default_row_sp)
            )
            .into_owned(),
            RectStep::ColSp { rows, cols, row_sp } => {
                let row_sp = crate::entities::prompt_values::length(row_sp);
                crate::tf!(
                    "ARRAYRECT  Column spacing <{}>  [{rows}×{cols}, row={row_sp}]:",
                    crate::entities::prompt_values::length(self.default_col_sp)
                )
                .into_owned()
            }
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if is_associative_keyword(text) {
            self.associative = !self.associative;
            defaults::set_array_assoc(f64::from(u8::from(self.associative)));
            return None;
        }
        if self.awaiting_base {
            self.awaiting_base = false;
            let mut parts = text.split(',');
            let parsed = (|| {
                let x = parts.next()?.trim().parse().ok()?;
                let y = parts.next()?.trim().parse().ok()?;
                let z = parts.next().and_then(|z| z.trim().parse().ok()).unwrap_or(0.0);
                Some(DVec3::new(x, y, z))
            })();
            return Some(match parsed {
                Some(pt) => {
                    self.base_point = Some(pt);
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError("Enter a base point as x,y[,z].".to_string()),
            });
        }
        if matches!(text.trim().to_ascii_uppercase().as_str(), "B" | "BASEPOINT" | "BP") {
            self.awaiting_base = true;
            return Some(CmdResult::NeedPoint);
        }
        let t = text.trim().replace(',', ".");
        let t = t.as_str();
        match self.step {
            RectStep::Rows => {
                // ARRAY starts here: the answer to a type question that is
                // already settled is no row count.
                if matches!(t.to_ascii_uppercase().as_str(), "R" | "RECTANGULAR") {
                    return Some(CmdResult::NeedPoint);
                }
                let rows = if t.is_empty() {
                    self.default_rows
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    let v = v.max(1);
                    if !array_items_within_limit(&[v as u64]) {
                        return Some(array_limit_error());
                    }
                    defaults::set_array_rows(v as f64);
                    self.default_rows = v;
                    v
                };
                self.step = RectStep::Cols { rows };
                None
            }
            RectStep::Cols { rows } => {
                let cols = if t.is_empty() {
                    self.default_cols
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    v.max(1)
                };
                if !array_items_within_limit(&[rows as u64, cols as u64]) {
                    return Some(array_limit_error());
                }
                if !t.is_empty() {
                    defaults::set_array_cols(cols as f64);
                    self.default_cols = cols;
                }
                self.step = RectStep::RowSp { rows, cols };
                None
            }
            RectStep::RowSp { rows, cols } => {
                let row_sp = if t.is_empty() {
                    self.default_row_sp
                } else {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(number_error());
                    };
                    v
                };
                self.step = RectStep::ColSp { rows, cols, row_sp };
                None
            }
            RectStep::ColSp { rows, cols, row_sp } => {
                let col_sp = if t.is_empty() {
                    self.default_col_sp
                } else {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(number_error());
                    };
                    v
                };
                if self.associative && world_plane(self.plane) {
                    return Some(CmdResult::Edit(DocumentEdit::AssocArray {
                        handles: self.handles.clone(),
                        base_point: self.base_point,
                        spec: crate::scene::assoc_array::AssocArraySpec::Rectangular {
                            columns: cols,
                            rows,
                            column_spacing: col_sp,
                            row_spacing: row_sp,
                        },
                    }));
                }
                Some(CmdResult::Edit(DocumentEdit::BatchCopy(
                    self.handles.clone(),
                    Self::build_transforms(rows, cols, row_sp, col_sp, self.plane),
                )))
            }
        }
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        let (rows, cols, row_sp, col_sp) = match self.step {
            RectStep::Rows => (
                self.default_rows,
                self.default_cols,
                self.default_row_sp,
                self.default_col_sp,
            ),
            RectStep::Cols { rows } => (
                rows,
                self.default_cols,
                self.default_row_sp,
                self.default_col_sp,
            ),
            RectStep::RowSp { rows, cols } => {
                (rows, cols, self.default_row_sp, self.default_col_sp)
            }
            RectStep::ColSp { rows, cols, row_sp } => (rows, cols, row_sp, self.default_col_sp),
        };
        // Defaults are only bounded one count at a time.
        if !array_items_within_limit(&[rows as u64, cols as u64]) {
            return vec![];
        }
        Self::build_transforms(rows, cols, row_sp, col_sp, self.plane)
            .iter()
            .flat_map(|t| {
                if let EntityTransform::Translate(delta) = t {
                    self.wire_models
                        .iter()
                        .map(|w| w.translated(delta.as_vec3()))
                        .collect::<Vec<_>>()
                } else {
                    vec![]
                }
            })
            .collect()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.awaiting_base {
            self.base_point = Some(pt);
            self.awaiting_base = false;
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        // Enter with empty input = use default for current step
        self.on_text_input("").map_or(CmdResult::NeedPoint, |r| r)
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for ArrayRectCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        crate::command::DynField::Scalar
    }
}

// ── Polar Array ────────────────────────────────────────────────────────────

enum PolarStep {
    Center,
    Count { center: DVec3 },
    Angle { center: DVec3, count: u32 },
}

pub struct ArrayPolarCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: PolarStep,
    default_count: u32,
    default_angle: f64,
    associative: bool,
    plane: WorkingPlane,
}

impl ArrayPolarCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            handles,
            wire_models,
            step: PolarStep::Center,
            default_count: (defaults::get_array_p_count() as u32).clamp(2, MAX_ARRAY_ITEMS as u32),
            default_angle: defaults::get_array_p_angle(),
            associative: defaults::get_array_assoc() != 0.0,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArrayPolarCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARRAYPOLAR"
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        vec![associative_option(self.associative)]
    }

    fn prompt(&self) -> String {
        match &self.step {
            PolarStep::Center => crate::tf!(
                "ARRAYPOLAR  Specify center point  [{} objects]:",
                self.handles.len()
            )
            .into_owned(),
            PolarStep::Count { .. } => {
                crate::tf!("ARRAYPOLAR  Enter item count <{}>:", self.default_count).into_owned()
            }
            PolarStep::Angle { count, .. } => crate::tf!(
                "ARRAYPOLAR  Enter total angle <{}>  [{count} items]:",
                crate::entities::prompt_values::angle(self.default_angle.to_radians())
            )
            .into_owned(),
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, PolarStep::Count { .. } | PolarStep::Angle { .. })
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if is_associative_keyword(text) {
            self.associative = !self.associative;
            defaults::set_array_assoc(f64::from(u8::from(self.associative)));
            return None;
        }
        let t = text.trim().replace(',', ".");
        let t = t.as_str();
        match &self.step {
            PolarStep::Count { center } => {
                let center = *center;
                let count = if t.is_empty() {
                    self.default_count
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    let v = v.max(2);
                    if !array_items_within_limit(&[v as u64]) {
                        return Some(array_limit_error());
                    }
                    defaults::set_array_p_count(v as f64);
                    self.default_count = v;
                    v
                };
                self.step = PolarStep::Angle { center, count };
                None
            }
            PolarStep::Angle { center, count } => {
                let center = *center;
                let count = *count;
                let total_deg = if t.is_empty() {
                    self.default_angle
                } else {
                    // Held in degrees, which is what the stored default is.
                    let Some(v) = crate::entities::common::parse_typed_angle(t) else {
                        return Some(number_error());
                    };
                    let v = v.to_degrees();
                    defaults::set_array_p_angle(v);
                    v
                };
                if self.associative && world_plane(self.plane) {
                    return Some(CmdResult::Edit(DocumentEdit::AssocArray {
                        handles: self.handles.clone(),
                        base_point: None,
                        spec: crate::scene::assoc_array::AssocArraySpec::Polar {
                            center,
                            items: count,
                            fill_angle: total_deg.to_radians(),
                        },
                    }));
                }
                let step_rad = polar_step(total_deg.to_radians(), count);
                let transforms = (1..count)
                    .map(|n| EntityTransform::Rotate {
                        center,
                        axis: self.plane.z,
                        angle_rad: step_rad * n as f64,
                    })
                    .collect();
                Some(CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), transforms)))
            }
            _ => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let (center, count, total_deg) = match &self.step {
            PolarStep::Center => (pt, self.default_count, self.default_angle),
            PolarStep::Count { center } => (*center, self.default_count, self.default_angle),
            PolarStep::Angle { center, count } => (*center, *count, self.default_angle),
        };
        let step_rad = polar_step(total_deg.to_radians(), count);
        let axis = self.plane.z;
        let mut out: Vec<WireModel> = (1..count)
            .flat_map(|n| {
                let angle_rad = step_rad * n as f64;
                self.wire_models
                    .iter()
                    .map(move |wire| wire.rotated_about_axis(center, axis, angle_rad))
            })
            .collect();
        // Rubber-band from center to cursor while picking the center point.
        if matches!(self.step, PolarStep::Center) {
            out.push(WireModel::solid(
                "rubber_band".into(),
                vec![center.as_vec3().to_array(), pt.as_vec3().to_array()],
                WireModel::CYAN,
                false,
            ));
        }
        out
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if let PolarStep::Center = self.step {
            self.step = PolarStep::Count { center: pt };
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").map_or(CmdResult::NeedPoint, |r| r)
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for ArrayPolarCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if matches!(self.step, PolarStep::Count { .. } | PolarStep::Angle { .. }) {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
}

// ── Path Array ─────────────────────────────────────────────────────────────
//
// ARRAYPATH:
//   Copies selected objects at equal arc-length intervals along a path entity.
//   1. Select path entity (Line, Arc, Circle, LwPolyline)
//   2. Enter item count (total, including the original at the path start)
//   → Returns BatchCopy with Translate transforms derived from path samples.

use crate::entities::curve::entity_curve;
use document::EntityType;
use std::f64::consts::PI as FPI;
use std::f64::consts::TAU as FTAU;
pub use crate::scene::assoc_array::{array_items_within_limit, MAX_ARRAY_ITEMS};
use crate::command::result::DocumentEdit;

// ── Path geometry helpers ──────────────────────────────────────────────────

// ── State machine ──────────────────────────────────────────────────────────

enum PathStep {
    SelectPath,
    /// Divide: the item count, spread over the whole path.
    Count {
        path_entity: EntityType,
    },
    /// Measure: the distance between items.
    Spacing {
        path_entity: EntityType,
    },
    /// Measure: how many items, at most as many as the path holds.
    MeasuredCount {
        path_entity: EntityType,
        spacing: f64,
        maximum: u32,
    },
}

pub struct ArrayPathCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    all_entities: Vec<EntityType>,
    step: PathStep,
    default_count: u32,
    /// Where the user clicked to select the path. The array starts from the
    /// path end nearest this point, so clicking near either end picks the
    /// travel direction (a stored arc is always CCW regardless of how it was
    /// drawn, so without this the array could run opposite to expectation).
    pick_pt: DVec3,
    /// Measure (items a fixed distance apart) rather than Divide.
    measure: bool,
    default_spacing: f64,
    associative: bool,
    plane: WorkingPlane,
}

/// The Method option button, labelled with the current method.
fn method_option(measure: bool) -> crate::command::CmdOption {
    crate::command::CmdOption {
        label: crate::t!(if measure {
            "Method: Measure"
        } else {
            "Method: Divide"
        })
        .into_owned(),
        keyword: "M".to_string(),
    }
}

impl ArrayPathCommand {
    pub fn new(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        all_entities: Vec<EntityType>,
    ) -> Self {
        Self {
            handles,
            wire_models,
            all_entities,
            step: PathStep::SelectPath,
            default_count: (defaults::get_array_path_count() as u32)
                .clamp(2, MAX_ARRAY_ITEMS as u32),
            pick_pt: DVec3::ZERO,
            measure: defaults::get_array_path_measure() != 0.0,
            default_spacing: defaults::get_array_path_spacing(),
            associative: defaults::get_array_assoc() != 0.0,
            plane: WorkingPlane::default(),
        }
    }

    /// Whether the pick chose the path's far end as the start.
    fn picked_end(&self, entity: &EntityType) -> bool {
        let Some(curve) = entity_curve(entity) else {
            return false;
        };
        let start = DVec3::from_array(curve.point_at_distance(0.0));
        let end = DVec3::from_array(curve.point_at_distance(curve.length()));
        self.pick_pt.distance_squared(end) < self.pick_pt.distance_squared(start)
    }

    /// The array as an associative path array, when that is on and the
    /// working plane is the world's.
    fn associative_result(
        &self,
        path_entity: &EntityType,
        items: u32,
        spacing: f64,
    ) -> Option<CmdResult> {
        (self.associative && world_plane(self.plane)).then(|| CmdResult::Edit(DocumentEdit::AssocArray {
            handles: self.handles.clone(),
            base_point: None,
            spec: crate::scene::assoc_array::AssocArraySpec::Path {
                path: path_entity.common().handle,
                items,
                spacing,
                divide: !self.measure,
                reversed: self.picked_end(path_entity),
            },
        }))
    }

    /// The step after the path is known, by the current method.
    fn first_step(&self, path_entity: EntityType) -> PathStep {
        if self.measure {
            PathStep::Spacing { path_entity }
        } else {
            PathStep::Count { path_entity }
        }
    }

    /// The spacing offered at the Measure prompt: the last one used, else
    /// one and a half times the selection's width, else a fifth of the path.
    fn offered_spacing(&self, path_entity: &EntityType) -> f64 {
        if self.default_spacing > 0.0 {
            return self.default_spacing;
        }
        let xs = self
            .wire_models
            .iter()
            .flat_map(|w| w.points.iter())
            .map(|p| p[0])
            .filter(|x| x.is_finite());
        let (lo, hi) = xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        });
        let width = f64::from(hi - lo);
        if width.is_finite() && width > 1e-9 {
            return width * 1.5;
        }
        entity_curve(path_entity).map_or(1.0, |curve| curve.length() / 5.0)
    }

    /// Items `spacing` apart that fit on the path, counting the first.
    fn measured_maximum(path_entity: &EntityType, spacing: f64) -> u32 {
        let Some(curve) = entity_curve(path_entity) else {
            return 1;
        };
        let length = curve.length();
        if !(spacing > 0.0) || !length.is_finite() {
            return 1;
        }
        let along = (length / spacing + 1e-9).floor();
        // A closed path ends where it starts: the last place is the first.
        let items = if curve.is_closed() {
            along
        } else {
            along + 1.0
        };
        items.clamp(1.0, MAX_ARRAY_ITEMS as f64) as u32
    }

    /// `count` points `spacing` apart from the path's start.
    fn spaced_samples(&self, entity: &EntityType, spacing: f64, count: usize) -> Vec<DVec3> {
        let Some(curve) = entity_curve(entity) else {
            return vec![];
        };
        let length = curve.length();
        // Walk from the end nearest the pick, as Divide does.
        let start_point = curve.point_at_distance(0.0);
        let end_point = curve.point_at_distance(length);
        let from_end = self.pick_pt.distance_squared(DVec3::from_array(end_point))
            < self
                .pick_pt
                .distance_squared(DVec3::from_array(start_point));
        (0..count)
            .map(|i| {
                let along = (spacing * i as f64).min(length);
                let p = curve.point_at_distance(if from_end { length - along } else { along });
                DVec3::new(p[0], p[1], p[2])
            })
            .collect()
    }

    /// The copies at `pts`, or `Cancel` when there are none.
    fn result(&self, pts: &[DVec3]) -> CmdResult {
        let transforms = Self::build_transforms(pts);
        if transforms.is_empty() {
            return CmdResult::Cancel;
        }
        CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), transforms))
    }

    /// The preview points of the current step.
    fn preview_samples(&self) -> Vec<DVec3> {
        match &self.step {
            PathStep::SelectPath => vec![],
            PathStep::Count { path_entity } => {
                self.oriented_samples(path_entity, self.default_count as usize)
            }
            PathStep::Spacing { path_entity } => {
                let spacing = self.offered_spacing(path_entity);
                let count = Self::measured_maximum(path_entity, spacing);
                self.spaced_samples(path_entity, spacing, count as usize)
            }
            PathStep::MeasuredCount {
                path_entity,
                spacing,
                maximum,
            } => self.spaced_samples(path_entity, *spacing, *maximum as usize),
        }
    }

    /// Sample the path and orient the points so index 0 is the end nearest the
    /// pick point, giving the user control over the array's travel direction.
    fn oriented_samples(&self, entity: &EntityType, count: usize) -> Vec<DVec3> {
        let mut pts = Self::sample_path(entity, count);
        if pts.len() >= 2 {
            let d_first = self.pick_pt.distance_squared(pts[0]);
            let d_last = self.pick_pt.distance_squared(pts[pts.len() - 1]);
            if d_last < d_first {
                pts.reverse();
            }
        }
        pts
    }

    /// Sample `count` evenly-spaced points along `entity`.
    /// `count` points spaced evenly **by distance** along the path.
    ///
    /// By distance, not by parameter. The two agree on a line, a circle and a
    /// circular arc, which is how a per-type version got away with confusing
    /// them; on an ellipse or a spline they do not, and copies laid out at
    /// even parameters bunch up wherever the parameter runs slow. The path's
    /// own OCS is honoured too, so an arc carrying a mirrored normal is
    /// walked along the side it is drawn on.
    fn sample_path(entity: &EntityType, count: usize) -> Vec<DVec3> {
        if count == 0 {
            return vec![];
        }
        let Some(curve) = entity_curve(entity) else {
            return vec![DVec3::ZERO; count];
        };
        let total = curve.length();
        if !total.is_finite() || total <= 0.0 {
            return vec![DVec3::ZERO; count];
        }
        // A closed path has no far end to stop short of, so the last copy
        // must not land on top of the first.
        let steps = if curve.is_closed() {
            count as f64
        } else {
            (count - 1).max(1) as f64
        };
        (0..count)
            .map(|i| {
                let p = curve.point_at_distance(total * (i as f64 / steps));
                DVec3::new(p[0], p[1], p[2])
            })
            .collect()
    }

    /// Continuous path-tangent angle (XY) at each sample, via central
    /// differences and unwrapped so the sequence stays smooth across an arc
    /// that turns more than ±π in total.
    fn tangents(pts: &[DVec3]) -> Vec<f64> {
        let n = pts.len();
        let mut a = vec![0.0f64; n];
        for i in 0..n {
            let prev = if i > 0 { pts[i - 1] } else { pts[i] };
            let next = if i + 1 < n { pts[i + 1] } else { pts[i] };
            let d = next - prev;
            a[i] = if d.x.abs() < 1e-12 && d.y.abs() < 1e-12 {
                if i > 0 {
                    a[i - 1]
                } else {
                    0.0
                }
            } else {
                d.y.atan2(d.x)
            };
        }
        // Unwrap to remove ±2π jumps.
        for i in 1..n {
            while a[i] - a[i - 1] > FPI {
                a[i] -= FTAU;
            }
            while a[i] - a[i - 1] <= -FPI {
                a[i] += FTAU;
            }
        }
        a
    }

    /// Build per-copy transforms that array the selection along the path with
    /// the items aligned to the path tangent (the first item keeps its drawn
    /// orientation; each copy rotates by the tangent change at its sample).
    /// On a straight path the tangent never changes, so every copy is a pure
    /// `Translate` — identical to a non-aligned array.
    fn build_transforms(pts: &[DVec3]) -> Vec<EntityTransform> {
        if pts.len() < 2 {
            return vec![];
        }
        let p0 = pts[0];
        let tans = Self::tangents(pts);
        let t0 = tans[0];
        pts.iter()
            .enumerate()
            .skip(1)
            .map(|(i, &p)| {
                let dth = tans[i] - t0;
                if dth.abs() < 1e-5 {
                    EntityTransform::Translate(p - p0)
                } else {
                    // The aligned copy is the rigid motion x' = p + R(x - p0),
                    // which is a pure rotation by `dth` about its fixed point.
                    let center = Self::rigid_center(p0, p, dth);
                    EntityTransform::Rotate {
                        center,
                        axis: DVec3::Z,
                        angle_rad: dth,
                    }
                }
            })
            .collect()
    }

    /// Fixed point of the rigid motion `x' = pi + R(dth)·(x - p0)`; rotating an
    /// entity by `dth` about this point reproduces that motion exactly.
    fn rigid_center(p0: DVec3, pi: DVec3, dth: f64) -> DVec3 {
        let (s, c) = dth.sin_cos();
        // b = pi - R·p0
        let bx = pi.x - (c * p0.x - s * p0.y);
        let by = pi.y - (s * p0.x + c * p0.y);
        // c = (I - R)^{-1} · b,  with (I-R)^{-1} = 1/(2(1-c)) [[1-c, -s],[s, 1-c]]
        let one_c = 1.0 - c;
        let det = 2.0 * one_c;
        DVec3::new(
            (one_c * bx - s * by) / det,
            (s * bx + one_c * by) / det,
            p0.z,
        )
    }
}

impl CadCommand for ArrayPathCommand {
    fn name(&self) -> &'static str {
        "ARRAYPATH"
    }

    fn prompt(&self) -> String {
        match &self.step {
            PathStep::SelectPath => crate::tf!(
                "ARRAYPATH  Select path entity  [{} objects]:",
                self.handles.len()
            )
            .into_owned(),
            PathStep::Count { .. } => {
                crate::tf!("ARRAYPATH  Enter item count <{}>:", self.default_count).into_owned()
            }
            PathStep::Spacing { path_entity } => crate::tf!(
                "ARRAYPATH  Enter distance between items along path <{}>:",
                crate::entities::prompt_values::length(self.offered_spacing(path_entity))
            )
            .into_owned(),
            PathStep::MeasuredCount { maximum, .. } => crate::tf!(
                "ARRAYPATH  Enter number of items <{}>  [maximum {}]:",
                maximum,
                maximum
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        match self.step {
            PathStep::Count { .. } | PathStep::Spacing { .. } => {
                vec![
                    method_option(self.measure),
                    associative_option(self.associative),
                ]
            }
            _ => Vec::new(),
        }
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, PathStep::SelectPath)
    }

    fn wants_text_input(&self) -> bool {
        !matches!(self.step, PathStep::SelectPath)
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() || self.handles.contains(&handle) {
            return CmdResult::NeedPoint;
        }
        if let Some(entity) = self
            .all_entities
            .iter()
            .find(|e| e.common().handle == handle)
            .cloned()
        {
            self.pick_pt = pt;
            self.step = self.first_step(entity);
        }
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if is_associative_keyword(text) && !matches!(self.step, PathStep::SelectPath) {
            self.associative = !self.associative;
            defaults::set_array_assoc(f64::from(u8::from(self.associative)));
            return None;
        }
        // M switches the method; DIVIDE / MEASURE name it, for scripts that
        // cannot know which one was used last.
        let method = match text.trim().to_ascii_uppercase().as_str() {
            "M" | "METHOD" | "_M" => Some(!self.measure),
            "DIVIDE" | "_DIVIDE" => Some(false),
            "MEASURE" | "_MEASURE" => Some(true),
            _ => None,
        };
        if let Some(measure) = method
            .filter(|_| matches!(self.step, PathStep::Count { .. } | PathStep::Spacing { .. }))
        {
            self.measure = measure;
            defaults::set_array_path_measure(f64::from(u8::from(self.measure)));
            let path_entity = match std::mem::replace(&mut self.step, PathStep::SelectPath) {
                PathStep::Count { path_entity } | PathStep::Spacing { path_entity } => path_entity,
                other => {
                    self.step = other;
                    return None;
                }
            };
            self.step = self.first_step(path_entity);
            return None;
        }
        let t = text.trim().replace(',', ".");
        match &self.step {
            PathStep::Spacing { path_entity } => {
                let spacing = if t.is_empty() {
                    self.offered_spacing(path_entity)
                } else {
                    match crate::entities::common::parse_typed_length(&t) {
                        Some(v) if v.is_finite() && v > 0.0 => v,
                        _ => return Some(number_error()),
                    }
                };
                self.default_spacing = spacing;
                defaults::set_array_path_spacing(spacing);
                let maximum = Self::measured_maximum(path_entity, spacing);
                self.step = PathStep::MeasuredCount {
                    path_entity: path_entity.clone(),
                    spacing,
                    maximum,
                };
                return None;
            }
            PathStep::MeasuredCount {
                path_entity,
                spacing,
                maximum,
            } => {
                let count = if t.is_empty() {
                    *maximum
                } else {
                    match typed_count(&t) {
                        Some(v) if v >= 1 => v.min(*maximum),
                        _ => return Some(count_error()),
                    }
                };
                if let Some(result) = self.associative_result(path_entity, count, *spacing) {
                    return Some(result);
                }
                let pts = self.spaced_samples(path_entity, *spacing, count as usize);
                return Some(self.result(&pts));
            }
            _ => {}
        }
        let PathStep::Count { path_entity } = &self.step else {
            return None;
        };
        let count = if t.is_empty() {
            self.default_count
        } else {
            let Some(v) = typed_count(&t) else {
                return Some(count_error());
            };
            let v = v.max(2);
            if !array_items_within_limit(&[v as u64]) {
                return Some(array_limit_error());
            }
            defaults::set_array_path_count(v as f64);
            self.default_count = v;
            v
        };
        if let Some(result) = self.associative_result(path_entity, count, 0.0) {
            return Some(result);
        }
        let pts = self.oriented_samples(path_entity, count as usize);
        Some(self.result(&pts))
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        let pts = self.preview_samples();
        let transforms = Self::build_transforms(&pts);
        transforms
            .iter()
            .flat_map(|t| match t {
                EntityTransform::Translate(delta) => self
                    .wire_models
                    .iter()
                    .map(|w| w.translated(delta.as_vec3()))
                    .collect::<Vec<_>>(),
                EntityTransform::Rotate {
                    center, angle_rad, ..
                } => self
                    .wire_models
                    .iter()
                    .map(|w| w.rotated(center.as_vec3(), *angle_rad as f32))
                    .collect::<Vec<_>>(),
                _ => vec![],
            })
            .collect()
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").map_or(CmdResult::NeedPoint, |r| r)
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }
}

impl crate::command::HoverEntity for ArrayPathCommand {
    fn on_hover_entity(&mut self, handle: Handle, _pt: DVec3) -> Vec<WireModel> {
        if handle.is_null() || self.handles.contains(&handle) {
            return vec![];
        }
        if !matches!(self.step, PathStep::SelectPath) {
            return vec![];
        }
        if let Some(entity) = self
            .all_entities
            .iter()
            .find(|e| e.common().handle == handle)
        {
            let pts = Self::sample_path(entity, 64);
            if pts.len() >= 2 {
                return vec![WireModel::solid(
                    "arraypath_hover".into(),
                    pts.iter()
                        .map(|p| [p.x as f32, p.y as f32, p.z as f32])
                        .collect(),
                    WireModel::hover(),
                    false,
                )
                .into_halo(WireModel::hover())];
            }
        }
        vec![]
    }
}

impl crate::command::DynamicInput for ArrayPathCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if matches!(self.step, PathStep::SelectPath) {
            crate::command::DynField::Point
        } else {
            crate::command::DynField::Scalar
        }
    }
}

// ── 3D Rectangular Array ──────────────────────────────────────────────────

/// ARRAY3D — rectangular array in X (columns), Z (rows in drawing plane), Y (levels up).
/// Prompts: rows → cols → levels → row spacing → col spacing → level spacing
#[derive(Debug, Clone, Copy)]
enum Array3DStep {
    Rows,
    Cols {
        rows: u32,
    },
    Levels {
        rows: u32,
        cols: u32,
    },
    RowSp {
        rows: u32,
        cols: u32,
        levels: u32,
    },
    ColSp {
        rows: u32,
        cols: u32,
        levels: u32,
        row_sp: f64,
    },
    LvlSp {
        rows: u32,
        cols: u32,
        levels: u32,
        row_sp: f64,
        col_sp: f64,
    },
}

pub struct Array3DCommand {
    handles: Vec<Handle>,
    step: Array3DStep,
}

impl Array3DCommand {
    pub fn new(handles: Vec<Handle>) -> Self {
        Self {
            handles,
            step: Array3DStep::Rows,
        }
    }

    fn build_transforms(
        rows: u32,
        cols: u32,
        levels: u32,
        row_sp: f64,
        col_sp: f64,
        lvl_sp: f64,
    ) -> Vec<EntityTransform> {
        let mut t = Vec::new();
        for l in 0..levels {
            for r in 0..rows {
                for c in 0..cols {
                    if l == 0 && r == 0 && c == 0 {
                        continue;
                    }
                    // Drawing plane is world XY: X = col dir, Y = row dir,
                    // Z = level (elevation).
                    t.push(EntityTransform::Translate(DVec3::new(
                        col_sp * c as f64,
                        row_sp * r as f64,
                        lvl_sp * l as f64,
                    )));
                }
            }
        }
        t
    }
}

impl CadCommand for Array3DCommand {
    fn name(&self) -> &'static str {
        "ARRAY3D"
    }

    fn prompt(&self) -> String {
        match self.step {
            Array3DStep::Rows => t!("ARRAY3D  Enter row count:").into_owned(),
            Array3DStep::Cols { rows } => {
                t!("ARRAY3D  Enter column count  [%{rows} rows]:", rows = rows).into_owned()
            }
            Array3DStep::Levels { rows, cols } => t!(
                "ARRAY3D  Enter level count  [%{rows}×%{cols}]:",
                rows = rows,
                cols = cols
            )
            .into_owned(),
            Array3DStep::RowSp { rows, cols, levels } => t!(
                "ARRAY3D  Row spacing  [%{rows}×%{cols}×%{levels}]:",
                rows = rows,
                cols = cols,
                levels = levels
            )
            .into_owned(),
            Array3DStep::ColSp {
                rows,
                cols,
                levels,
                row_sp,
            } => {
                let rs = crate::entities::prompt_values::length(row_sp);
                t!(
                    "ARRAY3D  Column spacing  [%{rows}×%{cols}×%{levels}, row=%{rs}]:",
                    rows = rows,
                    cols = cols,
                    levels = levels,
                    rs = rs
                )
                .into_owned()
            }
            Array3DStep::LvlSp {
                rows,
                cols,
                levels,
                row_sp,
                col_sp,
            } => {
                let rs = crate::entities::prompt_values::length(row_sp);
                let cs = crate::entities::prompt_values::length(col_sp);
                t!(
                    "ARRAY3D  Level spacing  [%{rows}×%{cols}×%{levels}, r=%{rs} c=%{cs}]:",
                    rows = rows,
                    cols = cols,
                    levels = levels,
                    rs = rs,
                    cs = cs
                )
                .into_owned()
            }
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim().replace(',', ".");
        let t = t.as_str();
        match self.step {
            Array3DStep::Rows => {
                let v = if t.is_empty() {
                    2
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    v.max(1)
                };
                if !array_items_within_limit(&[v as u64]) {
                    return Some(array_limit_error());
                }
                self.step = Array3DStep::Cols { rows: v };
                Some(CmdResult::NeedPoint)
            }
            Array3DStep::Cols { rows } => {
                let v = if t.is_empty() {
                    2
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    v.max(1)
                };
                if !array_items_within_limit(&[rows as u64, v as u64]) {
                    return Some(array_limit_error());
                }
                self.step = Array3DStep::Levels { rows, cols: v };
                Some(CmdResult::NeedPoint)
            }
            Array3DStep::Levels { rows, cols } => {
                let v = if t.is_empty() {
                    2
                } else {
                    let Some(v) = typed_count(t) else {
                        return Some(count_error());
                    };
                    v.max(1)
                };
                if !array_items_within_limit(&[rows as u64, cols as u64, v as u64]) {
                    return Some(array_limit_error());
                }
                self.step = Array3DStep::RowSp {
                    rows,
                    cols,
                    levels: v,
                };
                Some(CmdResult::NeedPoint)
            }
            Array3DStep::RowSp { rows, cols, levels } => {
                let v: f64 = if t.is_empty() {
                    1.0
                } else {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(number_error());
                    };
                    v
                };
                self.step = Array3DStep::ColSp {
                    rows,
                    cols,
                    levels,
                    row_sp: v,
                };
                Some(CmdResult::NeedPoint)
            }
            Array3DStep::ColSp {
                rows,
                cols,
                levels,
                row_sp,
            } => {
                let v: f64 = if t.is_empty() {
                    1.0
                } else {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(number_error());
                    };
                    v
                };
                self.step = Array3DStep::LvlSp {
                    rows,
                    cols,
                    levels,
                    row_sp,
                    col_sp: v,
                };
                Some(CmdResult::NeedPoint)
            }
            Array3DStep::LvlSp {
                rows,
                cols,
                levels,
                row_sp,
                col_sp,
            } => {
                let v: f64 = if t.is_empty() {
                    1.0
                } else {
                    let Some(v) = crate::entities::common::parse_typed_length(t) else {
                        return Some(number_error());
                    };
                    v
                };
                let transforms = Self::build_transforms(rows, cols, levels, row_sp, col_sp, v);
                Some(CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), transforms)))
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").map_or(CmdResult::NeedPoint, |r| r)
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        vec![]
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for Array3DCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        crate::command::DynField::Scalar
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARRAY3D", "3DARRAY"]
});

#[cfg(test)]
mod item_limit_tests {
    use super::*;

    #[test]
    fn item_limit_counts_every_dimension_without_overflow() {
        assert!(array_items_within_limit(&[MAX_ARRAY_ITEMS]));
        assert!(!array_items_within_limit(&[MAX_ARRAY_ITEMS + 1]));
        assert!(!array_items_within_limit(&[1_000, 1_000]));
        assert!(!array_items_within_limit(&[
            u32::MAX as u64,
            u32::MAX as u64,
            u32::MAX as u64
        ]));
    }

    #[test]
    fn oversized_counts_are_rejected_at_the_prompt() {
        let mut rect = ArrayRectCommand::new(vec![Handle::new(1)], Vec::new());
        assert!(rect.on_text_input("100000").is_none());
        assert!(matches!(
            rect.on_text_input("100000"),
            Some(CmdResult::ReportError(_))
        ));
        assert!(matches!(rect.step, RectStep::Cols { rows: 100_000 }));

        let mut polar = ArrayPolarCommand::new(vec![Handle::new(1)], Vec::new());
        polar.step = PolarStep::Count {
            center: DVec3::ZERO,
        };
        assert!(matches!(
            polar.on_text_input("4294967295"),
            Some(CmdResult::ReportError(_))
        ));

        let mut cube = Array3DCommand::new(vec![Handle::new(1)]);
        assert!(matches!(
            cube.on_text_input("300"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            cube.on_text_input("300"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            cube.on_text_input("2"),
            Some(CmdResult::ReportError(_))
        ));
    }
}

#[cfg(test)]
mod default_grid_tests {
    use super::*;
    use crate::scene::assoc_array::AssocArraySpec;

    fn wire(points: &[[f32; 3]]) -> WireModel {
        WireModel::solid("1".to_string(), points.to_vec(), WireModel::WHITE, false)
    }

    /// Start the command and accept every default with Enter.
    fn accept_defaults(wires: Vec<WireModel>) -> (u32, u32, f64, f64) {
        defaults::set_array_assoc(1.0);
        let mut cmd = ArrayRectCommand::new(vec![Handle::new(1)], wires);
        for _ in 0..3 {
            assert!(cmd.on_text_input("").is_none());
        }
        match cmd.on_enter() {
            CmdResult::Edit(DocumentEdit::AssocArray {
                spec:
                    AssocArraySpec::Rectangular {
                        columns,
                        rows,
                        column_spacing,
                        row_spacing,
                    },
                ..
            }) => (columns, rows, column_spacing, row_spacing),
            _ => panic!("accepting every default builds the array"),
        }
    }

    #[test]
    fn a_typed_array_type_is_not_a_row_count() {
        let mut rect = ArrayRectCommand::new(vec![Handle::new(1)], Vec::new());
        for word in ["R", "rectangular"] {
            assert!(matches!(rect.on_text_input(word), Some(CmdResult::NeedPoint)));
            assert!(matches!(rect.step, RectStep::Rows));
        }
        assert!(matches!(rect.on_text_input("x"), Some(CmdResult::ReportError(_))));
        assert!(rect.on_text_input("2").is_none());
        assert!(matches!(rect.step, RectStep::Cols { rows: 2 }));
    }

    #[test]
    fn default_grid_is_four_columns_by_three_rows_spaced_from_the_selection() {
        // 30 wide, 10 high, away from the origin.
        let rect = wire(&[
            [5.0, 7.0, 0.0],
            [35.0, 7.0, 0.0],
            [35.0, 17.0, 0.0],
            [5.0, 17.0, 0.0],
            [5.0, 7.0, 0.0],
        ]);
        let (columns, rows, column_spacing, row_spacing) = accept_defaults(vec![rect]);
        assert_eq!((columns, rows), (4, 3));
        assert!((column_spacing - 45.0).abs() < 1e-4, "column {column_spacing}");
        assert!((row_spacing - 15.0).abs() < 1e-4, "row {row_spacing}");
        // Neighbouring copies do not overlap the source.
        assert!(column_spacing >= 30.0 && row_spacing >= 10.0);
    }

    #[test]
    fn default_grid_of_a_flat_selection_uses_its_length_both_ways() {
        let line = wire(&[[0.0, 4.0, 0.0], [30.0, 4.0, 0.0]]);
        let (_, _, column_spacing, row_spacing) = accept_defaults(vec![line]);
        assert!((column_spacing - 45.0).abs() < 1e-4, "column {column_spacing}");
        assert!((row_spacing - 45.0).abs() < 1e-4, "row {row_spacing}");
    }

    #[test]
    fn default_grid_of_a_point_keeps_a_non_zero_spacing() {
        let point = wire(&[[3.0, 3.0, 0.0]]);
        let (_, _, column_spacing, row_spacing) = accept_defaults(vec![point]);
        assert!(column_spacing > 0.0 && row_spacing > 0.0);
        let (_, _, column_spacing, row_spacing) = accept_defaults(Vec::new());
        assert!(column_spacing > 0.0 && row_spacing > 0.0);
    }

    #[test]
    fn default_grid_follows_a_rotated_working_plane() {
        // 30 along world X is the plane's height when the plane is turned 90 degrees.
        let line = wire(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 10.0, 0.0]]);
        let mut cmd = ArrayRectCommand::new(vec![Handle::new(1)], vec![line]);
        let plane = WorkingPlane {
            x: DVec3::Y,
            y: DVec3::NEG_X,
            z: DVec3::Z,
            ..WorkingPlane::default()
        };
        cmd.set_working_plane(plane);
        assert!((cmd.default_col_sp - 15.0).abs() < 1e-4, "{}", cmd.default_col_sp);
        assert!((cmd.default_row_sp - 45.0).abs() < 1e-4, "{}", cmd.default_row_sp);
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// ARRAY reads its counts as whole numbers and its spacings as lengths.
    #[test]
    fn array_reads_counts_and_spacings() {
        in_units(4, || {
            let mut command = ArrayRectCommand::new(vec![], vec![]);
            let _ = command.on_text_input("=2*2");
            assert!(matches!(command.step, RectStep::Cols { rows: 4 }));

            let mut command = Array3DCommand::new(vec![]);
            command.step = Array3DStep::RowSp {
                rows: 2,
                cols: 2,
                levels: 2,
            };
            let _ = command.on_text_input("1cm");
            assert!(matches!(command.step, Array3DStep::ColSp { row_sp, .. } if row_sp == 10.0));
        });
    }
}

#[cfg(test)]
mod answer_tests {
    use super::*;

    fn error(result: Option<CmdResult>) -> bool {
        matches!(result, Some(CmdResult::ReportError(_)))
    }

    /// A word that is no number was taken as Enter: the default went in.
    #[test]
    fn a_word_does_not_accept_the_default() {
        let mut rect = ArrayRectCommand::new(vec![], vec![]);
        assert!(error(rect.on_text_input("wide")));
        // The type ARRAY asks for is already settled here.
        assert!(matches!(rect.on_text_input("R"), Some(CmdResult::NeedPoint)));
        assert!(matches!(rect.step, RectStep::Rows));
        assert!(rect.on_text_input("2").is_none() && rect.on_text_input("3").is_none());
        assert!(error(rect.on_text_input("wide")));
        assert!(matches!(rect.step, RectStep::RowSp { rows: 2, cols: 3 }));

        let mut polar = ArrayPolarCommand::new(vec![], vec![]);
        polar.step = PolarStep::Count { center: DVec3::ZERO };
        assert!(error(polar.on_text_input("I")));
        assert!(polar.on_text_input("4").is_none());
        assert!(error(polar.on_text_input("half")));
        assert!(matches!(polar.step, PolarStep::Angle { count: 4, .. }));

        let mut cube = Array3DCommand::new(vec![]);
        assert!(error(cube.on_text_input("P")));
        assert!(matches!(cube.step, Array3DStep::Rows));
    }

    /// The last item of an open polar array lies at the end of the fill
    /// angle, as in an associative one.
    #[test]
    fn an_open_polar_array_ends_at_its_fill_angle() {
        let angles = |fill: &str| {
            let mut polar = ArrayPolarCommand::new(vec![Handle::new(1)], vec![]);
            polar.associative = false;
            polar.step = PolarStep::Angle { center: DVec3::ZERO, count: 4 };
            match polar.on_text_input(fill) {
                Some(CmdResult::Edit(DocumentEdit::BatchCopy(_, turns))) => turns
                    .iter()
                    .map(|turn| match turn {
                        EntityTransform::Rotate { angle_rad, .. } => angle_rad.to_degrees().round(),
                        _ => panic!("a polar array only turns"),
                    })
                    .collect::<Vec<_>>(),
                _ => panic!("the angle ends the command"),
            }
        };
        assert_eq!(angles("90"), [30.0, 60.0, 90.0]);
        assert_eq!(angles("-90"), [-30.0, -60.0, -90.0]);
        assert_eq!(angles("360"), [90.0, 180.0, 270.0]);
    }
}

#[cfg(test)]
#[path = "array_prompt_units_tests.rs"]
mod array_prompt_units_tests;
