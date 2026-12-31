//! The scene's side of the parametric constraints: the glyph placements it
//! draws and hit-tests, and the Scene methods that keep each scope's
//! constraint set (`ocs_session::parametric_constraints`) in step with the
//! drawing.

pub use ocs_session::parametric_constraints::*;
use document::types::{Handle, Vector3};
use ocs_session::named_parameters::{DrivingValue, ParameterKinds, UnitTable};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Memoised key for `Scene::cached_glyph_placements`.
/// `sel_sig` hashes the hide sets the dynamic pills read on EVERY display
/// mode (`preview_hidden`, `command_preview_hidden`,
/// `hidden_dynamic_dimensions` — `constraint_glyph_placements_screen` filters
/// `entity_temporarily_hidden` unconditionally) PLUS, only when
/// `display_mode & 2 != 0`, the selection-gated sets (`selected`,
/// `hidden_parametric_constraints`, `shown_parametric_constraints`, and again
/// `preview_hidden` as a selection source). Hover and selection-highlight
/// state deliberately stay OUT — they only affect the highlight, never the
/// placement set. Isolation contents stay OUT — the isolation mutators bump
/// `constraints_epoch` instead, so no key input is needed for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphKey {
    pub scope: ParametricScope,
    pub c_epoch: u64,
    pub g_epoch: u64,
    pub cam_gen: u64,
    pub active_vp: Option<Handle>,
    pub layout_is_model: bool,
    pub vp_bits: (u32, u32),
    pub show_values: bool,
    pub disp: i16,
    pub bar: i16,
    pub sel_sig: u64,
    pub annotation_scale: u32,
}

/// One cached glyph placement: the `constraint_glyph_placements_screen`
/// tuple plus its precomputed overlay layout (`size`, `tangent_dx`,
/// `top_left`), so overlay consumers never re-clone labels or recompute
/// offsets. `is_selected` and the tooltip stay OUT — applied post-hoc.
#[derive(Debug, Clone)]
pub struct GlyphEntry {
    pub id: ConstraintId,
    pub anchor: iced::Point,
    pub outward: [f32; 2],
    pub label: Arc<str>,
    pub conflicting: bool,
    pub hover: Arc<[iced::Point]>,
    pub size: iced::Size,
    pub tangent_dx: f32,
    pub top_left: iced::Point,
}

// Single source of truth for constraint-glyph layout (Task 4): the overlay
// side was deleted and imports these instead, so the drawn pills, the
// hit-test, and the cached `top_left`/`tangent_dx` can never drift apart.
pub const GLYPH_SIZE: f32 = 14.0;
const GLYPH_PAD_X: f32 = 7.0;
const GLYPH_PAD_Y: f32 = 4.0;
const GLYPH_GAP: f32 = 6.0;
const GLYPH_ROW_GAP: f32 = 4.0;
const GLYPH_COINCIDENT_SIZE: f32 = 9.0;

pub fn glyph_is_compact(label: &str) -> bool {
    matches!(label, "≡" | "∈")
}

pub fn glyph_is_fixed(label: &str) -> bool {
    label == "F" || label == FIXED_POINT_GLYPH
}

pub fn glyph_is_vertical(label: &str) -> bool {
    label == "│" || label == VERTICAL_POINTS_GLYPH
}

pub fn constraint_glyph_size(label: &str) -> iced::Size {
    if glyph_is_compact(label) {
        return iced::Size::new(GLYPH_COINCIDENT_SIZE, GLYPH_COINCIDENT_SIZE);
    }
    if label == "G²"
        || glyph_is_fixed(label)
        || glyph_is_vertical(label)
        || label == DYNAMIC_DIMENSION_GLYPH
    {
        let side = GLYPH_SIZE + GLYPH_PAD_Y * 2.0;
        return iced::Size::new(side, side);
    }
    let w = label.chars().count() as f32 * GLYPH_SIZE * 0.62 + GLYPH_PAD_X * 2.0;
    let h = GLYPH_SIZE + GLYPH_PAD_Y * 2.0;
    iced::Size::new(w, h)
}

pub fn constraint_glyph_box(
    anchor: iced::Point,
    outward: [f32; 2],
    label: &str,
    tangent_offset: f32,
) -> (iced::Point, iced::Size) {
    let size = constraint_glyph_size(label);
    let gap = if glyph_is_compact(label) {
        1.0
    } else {
        GLYPH_GAP
    };
    let distance = outward[0].abs() * size.width * 0.5 + outward[1].abs() * size.height * 0.5 + gap;
    let tangent = [-outward[1], outward[0]];
    (
        iced::Point::new(
            anchor.x + outward[0] * distance + tangent[0] * tangent_offset - size.width * 0.5,
            anchor.y + outward[1] * distance + tangent[1] * tangent_offset - size.height * 0.5,
        ),
        size,
    )
}

pub fn constraint_glyph_offsets(glyphs: &[(iced::Point, [f32; 2], &str)]) -> Vec<f32> {
    let mut groups: rustc_hash::FxHashMap<[u32; 4], Vec<usize>> = rustc_hash::FxHashMap::default();
    for (index, (anchor, outward, _)) in glyphs.iter().enumerate() {
        groups
            .entry([
                anchor.x.to_bits(),
                anchor.y.to_bits(),
                outward[0].to_bits(),
                outward[1].to_bits(),
            ])
            .or_default()
            .push(index);
    }

    let mut offsets = vec![0.0; glyphs.len()];
    for indices in groups.values().filter(|indices| indices.len() > 1) {
        let half_extents: Vec<f32> = indices
            .iter()
            .map(|index| {
                let (_, outward, label) = &glyphs[*index];
                let size = constraint_glyph_size(label);
                let tangent = [-outward[1], outward[0]];
                tangent[0].abs() * size.width * 0.5 + tangent[1].abs() * size.height * 0.5
            })
            .collect();
        let total =
            half_extents.iter().sum::<f32>() * 2.0 + GLYPH_ROW_GAP * (indices.len() - 1) as f32;
        let mut cursor = -total * 0.5;
        for (index, half_extent) in indices.iter().zip(half_extents) {
            offsets[*index] = cursor + half_extent;
            cursor += half_extent * 2.0 + GLYPH_ROW_GAP;
        }
    }
    offsets
}

/// Hit-tests screen point `p` against the precomputed `top_left`/`size` boxes
/// in `entries` — the same pills `draw` renders, including the tangential
/// fan-out baked into `tangent_dx` at cache time. Returns the index of the
/// topmost (last-drawn) match. Shared by `Scene::constraint_glyph_hit` and
/// the overlay draw/hover paths so the clickable area can never drift from
/// what's drawn and no caller recomputes offsets.
pub fn glyph_hit_test_entries(entries: &[GlyphEntry], p: iced::Point) -> Option<usize> {
    entries.iter().enumerate().rev().find_map(|(index, entry)| {
        let within = p.x >= entry.top_left.x
            && p.x <= entry.top_left.x + entry.size.width
            && p.y >= entry.top_left.y
            && p.y <= entry.top_left.y + entry.size.height;
        within.then_some(index)
    })
}

/// The style overrides that give a dynamic dimension its size on a screen
/// where a pixel is `wpp` drawing units, and its text the place the reference
/// gives it.
fn dynamic_dimension_overrides(
    document: &document::Document,
    dimension: &document::entities::Dimension,
    wpp: f64,
) -> Vec<(i16, document::xdata::XDataValue)> {
    use crate::entities::dim_override as ov;
    use document::entities::Dimension;
    use document::xdata::XDataValue::{Integer16, Real};
    let style_name = &dimension.base().style_name;
    let style = document.dim_styles.iter().find(|style| {
        style.name.eq_ignore_ascii_case(style_name)
            || (style_name.trim().is_empty() && style.name.eq_ignore_ascii_case("Standard"))
    });
    let text_height = style
        .map(|style| style.dimtxt)
        .filter(|height| *height > 1e-9)
        .unwrap_or(0.18);
    let size_of =
        |value: Option<f64>, fallback: f64| value.filter(|size| *size > 1e-9).unwrap_or(fallback);
    let arrow_size = size_of(style.map(|style| style.dimasz), text_height);
    let extension_over = size_of(style.map(|style| style.dimexe), text_height * 0.5);
    let extension_offset = size_of(style.map(|style| style.dimexo), text_height * 0.25);
    let scale = wpp * f64::from(DYNAMIC_DIMENSION_TEXT_PX) / text_height;
    let mut overrides = Vec::with_capacity(8);
    // A radius or diameter constraint reads on its own dimension line, which
    // breaks around the text, so the text is centred on it rather than lifted
    // above it.
    if matches!(dimension, Dimension::Radius(_) | Dimension::Diameter(_)) {
        overrides.push((ov::DIMTAD, Integer16(0)));
    }
    // The gap hugs the text, so it follows the text's screen size. Arrowheads
    // and extension lines keep the style's size in drawing units: dividing by
    // the screen factor the style's DIMSCALE re-applies leaves them unchanged
    // as the view zooms.
    overrides.extend([
        (ov::DIMSCALE, Real(scale)),
        (ov::DIMGAP, Real(text_height * 0.25)),
        (ov::DIMEXO, Real(extension_offset / scale)),
        (ov::DIMEXE, Real(extension_over / scale)),
        (ov::DIMASZ, Real(arrow_size / scale)),
    ]);
    // The reference draws dynamic distance text horizontally; an angle's text
    // keeps its style's alignment.
    if !matches!(
        dimension,
        Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_)
    ) {
        overrides.extend([(ov::DIMTIH, Integer16(1)), (ov::DIMTOH, Integer16(1))]);
    }
    overrides
}

/// `dimension` has the override already.
fn has_override(
    dimension: &document::entities::Dimension,
    code: i16,
    value: &document::xdata::XDataValue,
) -> bool {
    use crate::entities::dim_override as ov;
    use document::xdata::XDataValue;
    let xdata = &dimension.base().common.extended_data;
    match value {
        XDataValue::Real(value) => {
            ov::real(xdata, code).is_some_and(|current| (current - value).abs() < 1e-9)
        }
        XDataValue::Integer16(value) => ov::int(xdata, code) == Some(*value),
        _ => false,
    }
}

/// What a dynamic dimension shows after a solve.
struct DynamicDimensionUpdate {
    dimension: Handle,
    text: String,
    /// Where the solve left the two constraint points.
    points: Option<(Vector3, Vector3)>,
    angle_points: Option<Vec<Vector3>>,
    /// The centre and radius of the measured circle.
    radial: Option<(glam::DVec3, f64)>,
}

impl DynamicDimensionUpdate {
    /// Bring `dimension` in step; false when it already was.
    fn apply(self, dimension: &mut document::entities::Dimension) -> bool {
        let mut changed = false;
        if let Some((first, second)) = self.points {
            if dynamic_dimension_follow_points(dimension, first, second) {
                changed = true;
            }
        }
        if let Some(angle_points) = self.angle_points {
            if dynamic_dimension_follow_angle(dimension, &angle_points) {
                changed = true;
            }
        }
        if let Some((center, radius)) = self.radial {
            if dynamic_dimension_follow_radial(dimension, center, radius) {
                changed = true;
            }
        }
        if dimension.base().user_text.as_deref() != Some(self.text.as_str()) {
            crate::entities::dimension::set_dimension_text_override(
                dimension.base_mut(),
                Some(self.text),
            );
            changed = true;
        }
        changed
    }
}

/// A piece of geometry relations are inferred from.
struct InferenceSource {
    handle: Handle,
    primitive: ocs_geom::geom2d::ParametricPrimitive,
    whole: ParametricRef,
    endpoints: [ParametricRef; 2],
}

/// The solver's inference settings for `settings`.
fn inference_settings(
    settings: &crate::scene::auto_constrain::AutoConstrainSettings,
) -> ocs_geom::geom2d::InferenceSettings {
    use ocs_geom::geom2d::{InferenceKind, InferenceSettings};
    use crate::scene::auto_constrain::AutoConstraintKind as Auto;
    let kind = |kind| match kind {
        Auto::Coincident => InferenceKind::Coincident,
        Auto::Collinear => InferenceKind::Collinear,
        Auto::Parallel => InferenceKind::Parallel,
        Auto::Perpendicular => InferenceKind::Perpendicular,
        Auto::Tangent => InferenceKind::Tangent,
        Auto::Concentric => InferenceKind::Concentric,
        Auto::Horizontal => InferenceKind::Horizontal,
        Auto::Vertical => InferenceKind::Vertical,
        Auto::Equal => InferenceKind::Equal,
    };
    InferenceSettings {
        priority: settings
            .priority
            .iter()
            .copied()
            .filter(|candidate| settings.enabled.contains(candidate))
            .map(kind)
            .collect(),
        distance_tolerance: settings.distance_tolerance,
        angle_tolerance_radians: settings.angle_tolerance_deg.to_radians(),
        tangent_must_share_point: settings.tangent_must_share_point,
        perpendicular_must_intersect: settings.perpendicular_must_intersect,
    }
}

/// `relation` between `sources` as a constraint.
fn inferred_relation(
    sources: &[InferenceSource],
    relation: ocs_geom::geom2d::InferredConstraint,
) -> (ConstraintKind, Vec<ParametricRef>) {
    use ocs_geom::geom2d::{ConstraintEndpoint, InferredConstraint};
    let marker = |endpoint| match endpoint {
        ConstraintEndpoint::Start => 0usize,
        ConstraintEndpoint::End => 1usize,
    };
    match relation {
        InferredConstraint::Coincident {
            first,
            first_endpoint,
            second,
            second_endpoint,
        } => (
            ConstraintKind::Coincident,
            vec![
                sources[first].endpoints[marker(first_endpoint)],
                sources[second].endpoints[marker(second_endpoint)],
            ],
        ),
        InferredConstraint::Collinear { first, second } => (
            ConstraintKind::Colinear,
            vec![sources[first].whole, sources[second].whole],
        ),
        InferredConstraint::Concentric { first, second } => (
            ConstraintKind::Concentric,
            vec![
                ParametricRef::center(sources[first].handle),
                ParametricRef::center(sources[second].handle),
            ],
        ),
        InferredConstraint::Parallel { first, second } => (
            ConstraintKind::Parallel,
            vec![sources[first].whole, sources[second].whole],
        ),
        InferredConstraint::Perpendicular { first, second } => (
            ConstraintKind::Perpendicular,
            vec![sources[first].whole, sources[second].whole],
        ),
        InferredConstraint::Horizontal { entity } => {
            (ConstraintKind::Horizontal, vec![sources[entity].whole])
        }
        InferredConstraint::Vertical { entity } => {
            (ConstraintKind::Vertical, vec![sources[entity].whole])
        }
        InferredConstraint::Tangent { first, second } => (
            ConstraintKind::Tangent,
            vec![sources[first].whole, sources[second].whole],
        ),
        InferredConstraint::Equal { first, second } => (
            ConstraintKind::Equal,
            vec![sources[first].whole, sources[second].whole],
        ),
    }
}

/// A glyph on the canvas: its constraint, anchor, outward direction, label,
/// whether the constraint is in conflict, and its hover points.
pub type GlyphPlacement = (
    ConstraintId,
    iced::Point,
    [f32; 2],
    String,
    bool,
    Vec<iced::Point>,
);

/// How the world shows on the canvas the glyphs are placed on.
struct GlyphView {
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
}

impl GlyphView {
    /// `point` in the view, before its place on the canvas is added.
    fn project(&self, point: Vector3) -> Option<glam::Vec2> {
        crate::scene::pick::grip::project_rte(
            glam::DVec3::new(point.x, point.y, point.z),
            self.view_rot,
            self.eye,
            self.bounds,
        )
    }

    fn on_canvas(&self, point: glam::Vec2) -> iced::Point {
        iced::Point::new(self.bounds.x + point.x, self.bounds.y + point.y)
    }
}

impl super::Scene {
    /// Expand through enabled constraints. Whole-object translations follow
    /// point connections; grip previews include curve relations as well.
    /// Delegates to [`ParametricConstraintSet::connected_handles`], which
    /// memoises the walk across grip-drag frames while the constraint set
    /// and the seed handles are unchanged.
    pub fn parametric_connected_handles(
        &self,
        scope: ParametricScope,
        seeds: &[Handle],
        include_curve_relations: bool,
    ) -> Vec<Handle> {
        let Some(set) = self.parametric_constraint_set(scope) else {
            return seeds.to_vec();
        };
        set.connected_handles(seeds, include_curve_relations)
    }

    pub fn is_parametric_constraint_visible(
        &self,
        scope: ParametricScope,
        id: ConstraintId,
    ) -> bool {
        !self.parametrics.hidden_parametric_constraints.contains(&(scope, id))
    }

    /// Rewrites every dynamic dimension's text from its constraint's
    /// parameter name and current value, in the CONSTRAINTNAMEFORMAT
    /// reading `constraint_name_format` selects, and moves its extension
    /// origins to where the solve left the constraint points.
    pub fn refresh_dynamic_dimension_texts(&mut self) {
        use crate::entities::common::{set_unit_context, unit_context, UnitContext};
        // The text is stored in this drawing, so it takes this drawing's
        // units, also when another drawing is the one on screen.
        let thread_units = unit_context();
        set_unit_context(UnitContext::from_header(&self.session.document.header));
        let mut updates = Vec::new();
        // A reference (driven) constraint's parameter follows the geometry.
        let mut followed: Vec<(String, f64)> = Vec::new();
        for set in &self.session.parametric_constraints {
            for (id, dimension) in &set.dimensions {
                let Some(constraint) = set.get(*id) else {
                    continue;
                };
                updates.extend(self.dynamic_dimension_update(
                    set,
                    constraint,
                    *dimension,
                    &mut followed,
                ));
            }
        }
        set_unit_context(thread_units);
        for (name, measured) in followed {
            let source = measured_expression(measured);
            if self.session.named_parameters.get(&name).map(|p| p.source.as_str()) != Some(source.as_str())
            {
                let _ = self.session.named_parameters.set(&name, &source);
            }
        }
        // One update for all of them: each update's bump runs this refresh
        // again, so updating one by one nested a bump per dimension (#4135).
        let mut changed_dimensions = Vec::new();
        for update in updates {
            let Some(document::EntityType::Dimension(mut dimension)) =
                self.session.document.get_entity(update.dimension).cloned()
            else {
                continue;
            };
            if update.apply(&mut dimension) {
                changed_dimensions.push(document::EntityType::Dimension(dimension));
            }
        }
        if !changed_dimensions.is_empty() {
            self.update_entities(changed_dimensions);
        }
    }

    /// What the dynamic `dimension` of `constraint` shows now. A measured
    /// reference parameter of the drawing's table is added to `followed`.
    fn dynamic_dimension_update(
        &self,
        set: &ParametricConstraintSet,
        constraint: &ParametricConstraint,
        dimension: Handle,
        followed: &mut Vec<(String, f64)>,
    ) -> Option<DynamicDimensionUpdate> {
        let model_table = set.local_parameters.is_empty();
        let table = if model_table {
            &self.session.named_parameters
        } else {
            &set.local_parameters
        };
        let world = |reference: &ParametricRef| {
            let entity = self.session.document.get_entity(reference.entity)?;
            resolve_point(entity, reference.marker?)
        };
        let points = match constraint.refs.as_slice() {
            [first, second, ..] => world(first).zip(world(second)),
            _ => None,
        };
        let reference = !constraint.enabled;
        let angular = matches!(
            constraint.kind,
            ConstraintKind::Angle | ConstraintKind::Angle3Point
        );
        let radial = matches!(
            constraint.kind,
            ConstraintKind::Radius | ConstraintKind::Diameter
        );
        let radial_now = radial
            .then(|| radial_geometry(&self.session.document, constraint))
            .flatten();
        let radial_measured = radial_now.map(|(_, radius)| {
            if constraint.kind == ConstraintKind::Diameter {
                radius * 2.0
            } else {
                radius
            }
        });
        let measured = points.filter(|_| !angular).map(|(first, second)| {
            let delta = second - first;
            let axis = match self
                .session.document
                .get_entity(dimension)
                .and_then(crate::entities::dimension::as_dimension)
            {
                Some(document::entities::Dimension::Linear(linear)) => {
                    Some((linear.rotation.cos(), linear.rotation.sin()))
                }
                _ => None,
            };
            match (constraint.kind, axis) {
                (ConstraintKind::DistanceX, _) => delta.x.abs(),
                (ConstraintKind::DistanceY, _) => delta.y.abs(),
                (ConstraintKind::DistanceDirected, Some((ax, ay))) => {
                    (delta.x * ax + delta.y * ay).abs()
                }
                _ => delta.length(),
            }
        });
        let measured = radial_measured.or(measured);
        let (name, value, source) = match &constraint.driving_param {
            Some(DrivingValue::Named(name)) => {
                let value = match (reference, measured) {
                    (true, Some(measured)) => {
                        if model_table {
                            followed.push((name.clone(), measured));
                        }
                        measured
                    }
                    _ => table.resolve(name).unwrap_or(f64::NAN),
                };
                let source = (!reference)
                    .then(|| table.get(name).map(|parameter| parameter.source.clone()))
                    .flatten();
                (name.clone(), value, source)
            }
            Some(DrivingValue::Literal(value)) => (String::new(), *value, None),
            None => return None,
        };
        let annotational = self.dimension_is_annotational(dimension);
        let decimals = angular.then(|| {
            let style = match self.session.document.get_entity(dimension) {
                Some(document::EntityType::Dimension(d)) => d.base().style_name.clone(),
                _ => String::new(),
            };
            angle_decimals(&self.session.document, Some(&style))
        });
        let angle_points = angular
            .then(|| angular_follow_points(&self.session.document, constraint))
            .flatten();
        let text = dynamic_dimension_text(
            &name,
            value,
            self.parametrics.constraint_name_format,
            reference,
            source.as_deref(),
            annotational,
            decimals,
        );
        Some(DynamicDimensionUpdate {
            dimension,
            text,
            // A radial dimension follows its own circle, not a pair
            // of constraint points.
            points: points.filter(|_| !radial),
            angle_points,
            radial: radial_now,
        })
    }

    pub fn should_display_parametric_constraint(
        &self,
        scope: ParametricScope,
        id: ConstraintId,
        kind: ConstraintKind,
        related_entity_selected: bool,
        display_mode: i16,
        bar_mode: i16,
    ) -> bool {
        self.is_parametric_constraint_visible(scope, id)
            && kind.bar_mode_bit().is_none_or(|bit| bar_mode & bit != 0)
            && (self.parametrics.shown_parametric_constraints.contains(&(scope, id))
                || (display_mode & 2 != 0 && related_entity_selected))
    }

    /// Apply display bit 1 at creation; bit 2 follows the current selection.
    pub fn note_parametric_constraint_applied(
        &mut self,
        scope: ParametricScope,
        id: ConstraintId,
        display_mode: i16,
    ) {
        self.parametrics.hidden_parametric_constraints.remove(&(scope, id));
        if display_mode & 1 != 0 {
            self.parametrics.shown_parametric_constraints.insert((scope, id));
        } else {
            self.parametrics.shown_parametric_constraints.remove(&(scope, id));
        }
        // Every production `add` flows through here, so this bump covers all
        // constraint creations (add / add_axis_constraint / AUTOCONSTRAIN /
        // DCCONVERT / Coincident / Equal / Fixed / dimensional handlers).
        self.bump_constraints_epoch();
    }

    pub fn set_parametric_constraint_visibility(
        &mut self,
        scope: ParametricScope,
        handles: Option<&[Handle]>,
        dimensional: bool,
        visible: bool,
    ) -> usize {
        let ids: Vec<_> = self
            .parametric_constraint_set(scope)
            .into_iter()
            .flat_map(|set| set.constraints.iter())
            .filter(|constraint| constraint.driving_param.is_some() == dimensional)
            .filter(|constraint| {
                handles.is_none_or(|handles| {
                    constraint
                        .refs
                        .iter()
                        .any(|reference| handles.contains(&reference.entity))
                })
            })
            .map(|constraint| constraint.id)
            .collect();
        for id in &ids {
            if visible {
                self.parametrics.hidden_parametric_constraints.remove(&(scope, *id));
                self.parametrics.shown_parametric_constraints.insert((scope, *id));
            } else {
                self.parametrics.hidden_parametric_constraints.insert((scope, *id));
                self.parametrics.shown_parametric_constraints.remove(&(scope, *id));
            }
        }
        self.refresh_hidden_dynamic_dimensions();
        if !ids.is_empty() {
            self.bump_constraints_epoch();
        }
        ids.len()
    }

    /// Makes sure the reference's dynamic dimension layer exists: hidden
    /// from the layer lists (the `*` prefix) and never plotted.
    pub fn ensure_dynamic_dimension_layer(&mut self) {
        if self.session.document.layers.contains(DYNAMIC_DIMENSION_LAYER) {
            return;
        }
        let mut layer = document::tables::Layer::new(DYNAMIC_DIMENSION_LAYER);
        layer.color = document::types::Color::from_index(7);
        layer.is_plottable = false;
        layer.handle = self.session.document.allocate_handle();
        let _ = self.session.document.layers.add(layer);
    }

    /// Replace an entity in place inside an open undo recording, keeping the
    /// previous version for undo. Out of line so a boxed entity handed over by
    /// the command driver never lands in its frame.
    #[inline(never)]
    pub fn replace_entity_recorded(&mut self, entity: Box<document::EntityType>) {
        let handle = entity.common().handle;
        let before = self.session.document.get_entity_arc(handle);
        self.record_undo_before(handle, before);
        self.update_entity(*entity);
    }

    /// The drawing's unit format or precision changed: the constraints' texts
    /// and the constraint marks are written in it.
    pub fn unit_format_changed(&mut self) {
        self.refresh_dynamic_dimension_texts();
        self.bump_constraints_epoch();
    }

    /// The drawing's parameters that a dimensional constraint or an object's
    /// property reads directly, each with the kind of value it takes there.
    pub fn driven_parameter_kinds(&self) -> Vec<(String, UnitTable)> {
        let constraints = self
            .session
            .parametric_constraints
            .iter()
            // A block with parameters of its own does not read the drawing's.
            .filter(|set| set.local_parameters.is_empty())
            .flat_map(|set| set.constraints.iter())
            .filter_map(|constraint| {
                let Some(DrivingValue::Named(name)) = &constraint.driving_param else {
                    return None;
                };
                let kind = match constraint.kind {
                    ConstraintKind::Angle | ConstraintKind::Angle3Point => UnitTable::Angle,
                    ConstraintKind::Distance
                    | ConstraintKind::DistanceX
                    | ConstraintKind::DistanceY
                    | ConstraintKind::DistanceDirected
                    | ConstraintKind::Radius
                    | ConstraintKind::Diameter => UnitTable::Length,
                    _ => return None,
                };
                Some((name.clone(), kind))
            });
        // Every property that takes a parameter is a size (a text height).
        let properties = crate::entities::property_link::drawing_links(&self.session.document)
            .map(|(_, link)| (link.name.to_string(), UnitTable::Length));
        constraints.chain(properties).collect()
    }

    /// Which of the drawing's parameters are lengths and which are angles.
    pub fn parameter_kinds(&self) -> ParameterKinds {
        self.session
            .named_parameters
            .kinds(self.driven_parameter_kinds())
    }

    /// A parameter's value as Properties and the Named Parameters dialog show
    /// it: a length or an angle in the drawing's units, a value of no known
    /// kind with four decimals. An angle value is in degrees.
    pub fn parameter_value_display(&self, value: f64, kind: Option<UnitTable>) -> String {
        match kind {
            Some(UnitTable::Length) => crate::entities::common::format_length(value),
            Some(UnitTable::Angle) => {
                constraint_angle_text(value, angle_decimals(&self.session.document, None))
            }
            None => format!("{value:.4}"),
        }
    }

    /// One parameter's value as -PARAMETERS prints it, with every decimal
    /// place (`100.0000`), or `**` when its formula has no value.
    pub fn parameter_value_text(&self, name: &str) -> String {
        let Ok(value) = self.session.named_parameters.resolve(name) else {
            return "**".to_string();
        };
        let kind = self.parameter_kinds().get(name).copied();
        crate::entities::common::with_all_places(|| self.parameter_value_display(value, kind))
    }

    /// True for a dynamic dimension of a dimensional constraint (not an
    /// annotational one, which is an ordinary plotted dimension).
    pub fn is_dynamic_dimension(&self, handle: Handle) -> bool {
        self.session.parametric_constraints.iter().any(|set| {
            set.dimensions
                .values()
                .any(|dimension| *dimension == handle)
        }) && !self.dimension_is_annotational(handle)
    }

    /// True when a dimensional constraint's dimension uses the annotational
    /// form: on an ordinary layer instead of the reference's constraints
    /// layer, drawn with its style, plotted, never rescaled to the screen.
    pub fn dimension_is_annotational(&self, handle: Handle) -> bool {
        self.session.document
            .get_entity(handle)
            .is_some_and(|entity| !is_dynamic_dimension_layer(&entity.common().layer))
    }

    /// The form a dimensional constraint's dimension uses, or `None` when the
    /// dimension no longer resolves.
    pub fn dimension_form(&self, handle: Handle) -> Option<&'static str> {
        self.session.document.get_entity(handle)?;
        Some(if self.dimension_is_annotational(handle) {
            "Annotational"
        } else {
            "Dynamic"
        })
    }

    /// The dimensions of the selected dimensional constraints. A constraint
    /// is selected through the dimension entity that draws it.
    pub fn selected_dimensional_constraint_dimensions(&self) -> Vec<Handle> {
        let selected = self.selected_handles_in_order();
        let mut handles: Vec<Handle> = Vec::new();
        for set in &self.session.parametric_constraints {
            for dimension in set.dimensions.values() {
                if selected.contains(dimension) && !handles.contains(dimension) {
                    handles.push(*dimension);
                }
            }
        }
        handles.sort_by_key(|handle| handle.value());
        handles
    }

    /// Switches a dimensional constraint's dimension between the dynamic and
    /// annotational forms, placing an annotational one on `annotational_layer`.
    /// Returns false when `handle` is not a dimensional constraint's dimension
    /// or already uses the requested form.
    pub fn set_dimensional_constraint_form(
        &mut self,
        handle: Handle,
        annotational: bool,
        annotational_layer: &str,
    ) -> bool {
        use crate::entities::dim_override as ov;
        let is_dimensional = self.session.parametric_constraints.iter().any(|set| {
            set.dimensions
                .values()
                .any(|dimension| *dimension == handle)
        });
        if !is_dimensional || self.dimension_is_annotational(handle) == annotational {
            return false;
        }
        let Some(mut entity) = self.session.document.get_entity(handle).cloned() else {
            return false;
        };
        if !matches!(entity, document::EntityType::Dimension(_)) {
            return false;
        }
        if annotational {
            entity
                .as_entity_mut()
                .set_layer(annotational_layer.to_string());
            entity.common_mut().color = document::types::Color::ByLayer;
            // The screen-size overrides belong to the dynamic form; an
            // annotational dimension draws at its style's size.
            for code in [
                ov::DIMSCALE,
                ov::DIMGAP,
                ov::DIMEXO,
                ov::DIMEXE,
                ov::DIMASZ,
                ov::DIMTAD,
                ov::DIMTIH,
                ov::DIMTOH,
            ] {
                ov::set_on_entity(&mut entity, code, None);
            }
        } else {
            self.ensure_dynamic_dimension_layer();
            entity
                .as_entity_mut()
                .set_layer(DYNAMIC_DIMENSION_LAYER.to_string());
            entity.common_mut().color = document::types::Color::Rgb {
                r: 103,
                g: 109,
                b: 118,
            };
        }
        self.update_entity(entity)
    }

    /// The document as written to a file: a dynamic dimension's screen-size
    /// overrides are a display matter and stay out of the file, and so does
    /// what resolving an external reference merged in (its geometry, nested
    /// blocks and styles), which the file never stores.
    ///
    /// `strip_xrefs` takes out what resolving the external references merged
    /// in; the file code supplies it (`io::xref::strip_resolved_xref_content`).
    pub fn document_for_save_with(
        &self,
        strip_xrefs: fn(&mut document::Document),
    ) -> document::Document {
        use crate::entities::dim_override as ov;
        let mut stages = SaveStages::new();
        let mut document = self.session.document.clone();
        stages.mark("clone");
        for set in &self.session.parametric_constraints {
            for handle in set.dimensions.values().copied() {
                if self.dimension_is_annotational(handle) {
                    continue;
                }
                for code in [
                    ov::DIMSCALE,
                    ov::DIMGAP,
                    ov::DIMEXO,
                    ov::DIMEXE,
                    ov::DIMASZ,
                    ov::DIMTAD,
                    ov::DIMTIH,
                    ov::DIMTOH,
                ] {
                    ov::set(&mut document, handle, code, None);
                }
            }
        }
        stages.mark("dims");
        crate::scene::block_actions::instance::remove_erased_dictionaries(
            &mut document,
            &self.session.erased_dictionaries,
        );
        stages.mark("erased");
        strip_xrefs(&mut document);
        stages.mark("xrefs");
        // Centre marks and centre lines go out in their stored form.
        crate::scene::center_native::export(&mut document);
        stages.mark("centers");
        crate::entities::field::stamp_save_dates(&mut document);
        stages.mark("fields");
        // Each table keeps where its cell contents sit (a DXF file writes
        // them beside the table).
        let tables: Vec<_> = document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Table(table) => Some(table.common.handle),
                _ => None,
            })
            .collect();
        for handle in tables {
            let Some(document::EntityType::Table(table)) = document.get_entity(handle) else {
                continue;
            };
            let mut table = (**table).clone();
            crate::entities::table::store_cell_geometry(
                &mut table,
                &document,
                self.table_modified_since_save(handle),
            );
            if let Some(document::EntityType::Table(stored)) = document.get_entity_mut(handle) {
                **stored = table;
            }
        }
        stages.mark("tables");
        for name in &self.layout_setup.unopened_layouts {
            crate::scene::write_layout_unopened(&mut document, name);
        }
        stages.mark("layouts");
        // EXTMIN / EXTMAX: the model's extents as it is saved (an empty
        // model keeps the unset values).
        if let Some((min, max)) = self.model_extents_for_save() {
            let header = &mut document.header;
            header.model_space_extents_min = document::types::Vector3::new(min.x, min.y, min.z);
            header.model_space_extents_max = document::types::Vector3::new(max.x, max.y, max.z);
        }
        stages.mark("extents");
        stages.report();
        document
    }

    /// Gives every dynamic dimension a DIMSCALE override that keeps its
    /// text, arrows and offsets at a screen size (the reference draws them
    /// at a constant pixel size whatever the zoom). Runs whenever the camera
    /// changed; `force` re-applies after a dimension was created or loaded.
    pub fn refresh_dynamic_dimension_scales(&mut self, force: bool) {
        let Some(wpp) = self.world_per_pixel() else {
            return;
        };
        if !force && self.parametrics.dynamic_dimension_camera_gen == Some(self.epochs.camera_generation) {
            return;
        }
        self.parametrics.dynamic_dimension_camera_gen = Some(self.epochs.camera_generation);
        let handles: Vec<Handle> = self
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.dimensions.values().copied())
            .collect();
        let mut changes = Vec::new();
        for handle in handles {
            let Some(document::EntityType::Dimension(dimension)) = self.session.document.get_entity(handle)
            else {
                continue;
            };
            // An annotational dimension keeps its style's size.
            if self.dimension_is_annotational(handle) {
                continue;
            }
            let changed: Vec<_> =
                dynamic_dimension_overrides(&self.session.document, dimension, f64::from(wpp))
                    .into_iter()
                    .filter(|(code, value)| !has_override(dimension, *code, value))
                    .collect();
            if changed.is_empty() {
                continue;
            }
            for (code, value) in changed {
                crate::entities::dim_override::set(
                    &mut self.session.document,
                    handle,
                    code,
                    Some(value),
                );
            }
            // A stored picture was drawn at the size of an earlier view.
            // Drawn from it, the text would keep that size while the lock
            // mark is placed for the new one. Only the reference goes: the
            // next save draws the picture again.
            if let Some(document::EntityType::Dimension(dimension)) =
                self.session.document.get_entity_mut(handle)
            {
                dimension.base_mut().block_name.clear();
            }
            changes.push((handle, super::ChangeKind::Modified));
        }
        // Only the dimensions' look changed: no solve, no associative pass and
        // no native-graph sweep (a full bump here froze every zoom for ~1 s on
        // large drawings). The block variant also redraws a block that holds one.
        if !changes.is_empty() {
            self.bump_entities_restyled_with_block_deps(&changes, &[], &[]);
        }
    }

    /// Give a dimension that is not in the drawing yet the size a dynamic
    /// dimension has in this view.
    pub fn size_as_dynamic_dimension(&self, entity: &mut document::EntityType) {
        let (Some(wpp), document::EntityType::Dimension(dimension)) =
            (self.world_per_pixel(), &*entity)
        else {
            return;
        };
        for (code, value) in
            dynamic_dimension_overrides(&self.session.document, dimension, f64::from(wpp))
        {
            crate::entities::dim_override::set_on_entity(entity, code, Some(value));
        }
    }

    /// Re-derives which dynamic dimensions stay off screen (DCHIDE, or
    /// DYNCONSTRAINTDISPLAY 0 for all of them) and redraws the ones that
    /// changed.
    pub fn refresh_hidden_dynamic_dimensions(&mut self) {
        let linked: rustc_hash::FxHashSet<Handle> = self
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.dimensions.values().copied())
            .collect();
        // A dynamic dimension whose constraint did not load cannot be driven
        // or placed on screen; like a viewer, leave it undrawn.
        let orphans: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Dimension(_))
                    && is_dynamic_dimension_layer(&entity.common().layer)
                    && !linked.contains(&entity.common().handle)
            })
            .map(|entity| entity.common().handle)
            .collect();
        let mut desired: rustc_hash::FxHashSet<Handle> = self
            .session.parametric_constraints
            .iter()
            .flat_map(|set| {
                set.dimensions.iter().filter_map(|(id, dimension)| {
                    (!self.dimension_is_annotational(*dimension)
                        && (!self.parametrics.dynamic_constraint_display
                            || !self.is_parametric_constraint_visible(set.scope, *id)))
                    .then_some(*dimension)
                })
            })
            .collect();
        desired.extend(orphans);
        if desired == self.parametrics.hidden_dynamic_dimensions {
            return;
        }
        let changes: Vec<_> = self
            .parametrics.hidden_dynamic_dimensions
            .symmetric_difference(&desired)
            .copied()
            .map(|handle| (handle, super::ChangeKind::Modified))
            .collect();
        self.parametrics.hidden_dynamic_dimensions = desired;
        // The memoised glyph placements read this set on every display mode
        // (dynamic pills filter `entity_temporarily_hidden` unconditionally),
        // so a change here must invalidate them — this covers all four
        // callers, including the DYNCONSTRAINTDISPLAY toggle that has no
        // call-site bump of its own.
        self.bump_constraints_epoch();
        self.bump_entities(&changes);
    }

    /// Enables or disables one constraint without losing it — the production
    /// path for toggling `ParametricConstraint::enabled` (a re-solve skips a
    /// disabled constraint; glyph placements filter it out). Returns whether
    /// a constraint with `id` exists in `scope`. Bumps the constraints epoch
    /// exactly when the value actually changes so future callers cannot
    /// introduce a stale-glyph path by writing the field directly.
    pub fn set_constraint_enabled(
        &mut self,
        scope: ParametricScope,
        id: ConstraintId,
        enabled: bool,
    ) -> bool {
        let mut found = false;
        let mut changed = false;
        if let Some(set) = self
            .session.parametric_constraints
            .iter_mut()
            .find(|set| set.scope == scope)
        {
            if let Some(constraint) = set.constraints.iter_mut().find(|c| c.id == id) {
                found = true;
                if constraint.enabled != enabled {
                    constraint.enabled = enabled;
                    changed = true;
                }
            }
        }
        if changed {
            self.bump_constraints_epoch();
        }
        found
    }

    /// Infers relations already present in the selected geometry.
    pub fn inferred_parametric_constraints(
        &self,
        scope: ParametricScope,
        handles: &[Handle],
        settings: &crate::scene::auto_constrain::AutoConstrainSettings,
    ) -> Vec<(ConstraintKind, Vec<ParametricRef>)> {
        use ocs_geom::geom2d::{infer_constraints_with_settings, InferredConstraint};
        let sources = self.inference_sources(handles);
        let primitives: Vec<_> = sources.iter().map(|source| source.primitive).collect();
        let inference_settings = inference_settings(settings);
        let mut mapped: Vec<_> = infer_constraints_with_settings(&primitives, &inference_settings)
            .into_iter()
            .filter(|relation| {
                !matches!(relation, InferredConstraint::Coincident { first, second, .. }
                        if sources[*first].handle == sources[*second].handle)
            })
            .map(|relation| inferred_relation(&sources, relation))
            .collect();
        if let Some(existing) = self.parametric_constraint_set(scope) {
            mapped.retain(|(kind, refs)| {
                !existing.constraints.iter().any(|constraint| {
                    constraint.kind == *kind
                        && (constraint.refs == *refs
                            || (constraint.refs.len() == 2
                                && refs.len() == 2
                                && constraint.refs[0] == refs[1]
                                && constraint.refs[1] == refs[0]))
                })
            });
        }
        mapped.retain(|(kind, refs)| {
            self.validate_parametric_constraint(*kind, refs, None)
                .is_ok()
        });
        mapped
    }

    /// The lines, circles and arcs of `handles`, a polyline by its straight
    /// segments.
    fn inference_sources(&self, handles: &[Handle]) -> Vec<InferenceSource> {
        use ocs_geom::geom2d::{Arc, Circle, Line, ParametricPrimitive};
        let mut sources = Vec::new();
        for handle in handles {
            match self.session.document.get_entity(*handle) {
                Some(document::EntityType::Line(line)) => sources.push(InferenceSource {
                    handle: *handle,
                    primitive: ParametricPrimitive::Line(Line {
                        start: [line.start.x, line.start.y],
                        end: [line.end.x, line.end.y],
                    }),
                    whole: ParametricRef::whole(*handle),
                    endpoints: [
                        ParametricRef::point(*handle, 0),
                        ParametricRef::point(*handle, 1),
                    ],
                }),
                Some(document::EntityType::Circle(circle)) => sources.push(InferenceSource {
                    handle: *handle,
                    primitive: ParametricPrimitive::Circle(Circle {
                        centre: [circle.center.x, circle.center.y],
                        radius: circle.radius,
                    }),
                    whole: ParametricRef::whole(*handle),
                    endpoints: [
                        ParametricRef::center(*handle),
                        ParametricRef::center(*handle),
                    ],
                }),
                Some(document::EntityType::Arc(arc)) => sources.push(InferenceSource {
                    handle: *handle,
                    primitive: ParametricPrimitive::Arc(Arc {
                        centre: [arc.center.x, arc.center.y],
                        radius: arc.radius,
                        start_angle: arc.start_angle,
                        end_angle: arc.end_angle,
                    }),
                    whole: ParametricRef::whole(*handle),
                    endpoints: [
                        ParametricRef::point(*handle, 0),
                        ParametricRef::point(*handle, 1),
                    ],
                }),
                Some(document::EntityType::LwPolyline(polyline)) => {
                    let Some(world) = crate::entities::curve::lwpolyline_world_xy(polyline) else {
                        continue;
                    };
                    let count = world.vertices.len();
                    for index in 0..count {
                        let next = index + 1;
                        if next >= count && !world.is_closed {
                            break;
                        }
                        if world.vertices[index].bulge.abs() > 1e-9 {
                            continue;
                        }
                        let a = world.vertices[index].location;
                        let b = world.vertices[next % count].location;
                        sources.push(InferenceSource {
                            handle: *handle,
                            primitive: ParametricPrimitive::Line(Line {
                                start: [a.x, a.y],
                                end: [b.x, b.y],
                            }),
                            whole: ParametricRef::segment(*handle, index),
                            endpoints: [
                                ParametricRef::point(*handle, index as i32),
                                ParametricRef::point(*handle, (next % count) as i32),
                            ],
                        });
                    }
                }
                Some(document::EntityType::Polyline2D(polyline)) => {
                    let count = polyline.vertices.len();
                    for index in 0..count {
                        let next = index + 1;
                        if next >= count && !polyline.is_closed() {
                            break;
                        }
                        if polyline.vertices[index].bulge.abs() > 1e-9 {
                            continue;
                        }
                        let a = polyline.vertices[index].location;
                        let b = polyline.vertices[next % count].location;
                        sources.push(InferenceSource {
                            handle: *handle,
                            primitive: ParametricPrimitive::Line(Line {
                                start: [a.x, a.y],
                                end: [b.x, b.y],
                            }),
                            whole: ParametricRef::segment(*handle, index),
                            endpoints: [
                                ParametricRef::point(*handle, index as i32),
                                ParametricRef::point(*handle, (next % count) as i32),
                            ],
                        });
                    }
                }
                _ => continue,
            }
        }
        sources
    }

    /// Infer only endpoint/vertex coincidences from the selected objects.
    /// Unlike the broader automatic constraint pass, this includes spline,
    /// ellipse, and polyline vertices while leaving centers and midpoints to
    /// their dedicated constraint kinds.
    pub fn inferred_coincident_constraints(
        &self,
        scope: ParametricScope,
        handles: &[Handle],
    ) -> Vec<Vec<ParametricRef>> {
        let owner = scope.owner_handle(&self.session.document);
        let mut sources = Vec::new();
        let mut seen_handles = std::collections::HashSet::new();
        for handle in handles.iter().copied() {
            if !seen_handles.insert(handle) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if entity.common().owner_handle != owner {
                continue;
            }
            for (marker, point) in super::dimension_assoc::source_points(entity)
                .into_iter()
                .enumerate()
            {
                sources.push((ParametricRef::point(handle, marker as i32), point));
            }
        }

        let existing = self.parametric_constraint_set(scope);
        let mut inferred = Vec::new();
        for first in 0..sources.len() {
            for second in first + 1..sources.len() {
                if sources[first].0.entity == sources[second].0.entity
                    || (sources[first].1 - sources[second].1).length_squared()
                        > COINCIDENT_EPSILON_SQ
                {
                    continue;
                }
                let refs = vec![sources[first].0, sources[second].0];
                let already_exists = existing.is_some_and(|set| {
                    set.constraints.iter().any(|constraint| {
                        constraint.kind == ConstraintKind::Coincident
                            && constraint.refs.len() == 2
                            && (constraint.refs == refs
                                || (constraint.refs[0] == refs[1] && constraint.refs[1] == refs[0]))
                    })
                });
                if !already_exists
                    && self
                        .validate_parametric_constraint(ConstraintKind::Coincident, &refs, None)
                        .is_ok()
                {
                    inferred.push(refs);
                }
            }
        }
        inferred
    }

    /// The constraint set for `scope`, if one has been created.
    pub fn parametric_constraint_set(
        &self,
        scope: ParametricScope,
    ) -> Option<&ParametricConstraintSet> {
        self.session.parametric_constraints
            .iter()
            .find(|s| s.scope == scope)
    }

    /// The constraint set for `scope`, creating an empty one on first use.
    /// The `pub` `parametric_constraints` field itself stays private so
    /// nothing outside this module can end up with two sets for the same
    /// scope — this is the one way to reach a scope's set for both reading
    /// and mutating.
    pub fn parametric_constraint_set_mut(
        &mut self,
        scope: ParametricScope,
    ) -> &mut ParametricConstraintSet {
        let sets = &mut self.session.parametric_constraints;
        let index = sets
            .iter()
            .position(|s| s.scope == scope)
            .unwrap_or_else(|| {
                sets.push(ParametricConstraintSet::new(scope));
                sets.len() - 1
            });
        &mut sets[index]
    }

    /// Screen-projected parametric-constraint glyph placements for `scope`:
    /// `(id, anchor, outward_screen_direction, label, is_conflicting,
    /// hover_points)` for every enabled, visible constraint whose glyph
    /// projects on-screen.
    /// `vp_size` is the full canvas size (as `SelectionView::vp_size`
    /// reports it), matching what `viewport_edit_frame`/
    /// `active_model_tile_bounds` expect. Mirrors the projection
    /// `crate::app::view` builds its own render list with. The memoised
    /// [`cached_glyph_placements`](Self::cached_glyph_placements) maps these
    /// same `(anchor, outward, label)` triples through
    /// [`constraint_glyph_box`](crate::scene::parametric_constraints::constraint_glyph_box)/
    /// [`constraint_glyph_offsets`](crate::scene::parametric_constraints::constraint_glyph_offsets),
    /// so hit-testing can never drift from what's actually drawn.
    pub fn constraint_glyph_placements_screen(
        &self,
        scope: ParametricScope,
        vp_size: (f32, f32),
        show_values: bool,
        display_mode: i16,
        bar_mode: i16,
    ) -> Vec<GlyphPlacement> {
        let Some(set) = self.parametric_constraint_set(scope) else {
            return Vec::new();
        };
        if set.constraints.is_empty() {
            return Vec::new();
        }
        let view = self.glyph_view(vp_size);
        let mut placements = set
            .constraints
            .iter()
            // A dynamic dimension is its constraint's whole display.
            .filter(|c| c.enabled && !set.dimensions.contains_key(&c.id))
            .filter(|c| {
                let selected = c.refs.iter().any(|reference| {
                    self.session.selection_set.selected.contains(&reference.entity)
                        || self.previews.preview_hidden.contains(&reference.entity)
                });
                self.should_display_parametric_constraint(
                    scope,
                    c.id,
                    c.kind,
                    selected,
                    display_mode,
                    bar_mode,
                )
            })
            .flat_map(|c| self.glyph_placements_of(set, c, &view, show_values))
            .collect::<Vec<_>>();
        // The reference marks an object once for Equal however many
        // relations of that kind it carries; the stacked duplicates only
        // repeated the same badge.
        let mut equal_anchors: Vec<iced::Point> = Vec::new();
        placements.retain(|(_, point, _, label, _, _)| {
            if label != "=" {
                return true;
            }
            if equal_anchors
                .iter()
                .any(|seen| (seen.x - point.x).abs() < 0.5 && (seen.y - point.y).abs() < 0.5)
            {
                return false;
            }
            equal_anchors.push(*point);
            true
        });
        // A dynamic dimension carries the reference's lock mark at the
        // start of its text instead of a constraint bar.
        for (id, dimension) in &set.dimensions {
            placements.extend(self.dynamic_dimension_glyph(set, *id, *dimension, &view));
        }
        placements
    }

    /// How the world shows on a canvas of `vp_size`, through the edited
    /// viewport or the active model tile.
    fn glyph_view(&self, vp_size: (f32, f32)) -> GlyphView {
        let edit_frame = self.viewport_edit_frame(vp_size);
        let bounds = match &edit_frame {
            Some((_, full)) => *full,
            None => self.active_model_tile_bounds(vp_size.0, vp_size.1),
        };
        let (view_rot, eye) = if let Some((cam, _)) = &edit_frame {
            (cam.view_proj_rte(bounds), cam.eye())
        } else {
            let cam = self.view_state.camera.borrow();
            (cam.view_proj_rte(bounds), cam.eye())
        };
        GlyphView { view_rot, eye, bounds }
    }

    /// The bars of the constraint `c`, one per object it marks.
    fn glyph_placements_of(
        &self,
        set: &ParametricConstraintSet,
        c: &ParametricConstraint,
        view: &GlyphView,
        show_values: bool,
    ) -> Vec<GlyphPlacement> {
        let is_conflicting = set.conflicts.iter().any(|(id, _)| *id == c.id);
        let base_label = if c.kind == ConstraintKind::Fixed {
            fixed_glyph_label(c).to_string()
        } else if c.kind == ConstraintKind::Vertical {
            vertical_glyph_label(c).to_string()
        } else if show_values {
            glyph_label(c)
        } else {
            c.kind.glyph_symbol().to_string()
        };
        let hover_points: Vec<iced::Point> = constraint_hover_points(&self.session.document, c)
            .into_iter()
            .filter_map(|hover_point| {
                let point = view.on_canvas(view.project(hover_point)?);
                (point.x.is_finite() && point.y.is_finite()).then_some(point)
            })
            .collect();
        glyph_placements(&self.session.document, c)
            .into_iter()
            .enumerate()
            .filter_map(|(index, (anchor, outward))| {
                let label = if c.kind == ConstraintKind::Symmetric {
                    if index == 2 {
                        "S│".to_string()
                    } else if c.refs.get(index).is_some_and(|reference| {
                        reference.marker.is_some() && reference.segment_index().is_none()
                    }) {
                        "S•".to_string()
                    } else {
                        "S◇".to_string()
                    }
                } else {
                    base_label.clone()
                };
                let screen = view.project(anchor)?;
                let outward_screen = view.project(Vector3::new(
                    anchor.x + outward.x,
                    anchor.y + outward.y,
                    anchor.z + outward.z,
                ))?;
                let direction = (outward_screen - screen).normalize_or(glam::Vec2::NEG_Y);
                let point = view.on_canvas(screen);
                point.x.is_finite().then(|| {
                    (
                        c.id,
                        point,
                        direction.to_array(),
                        label,
                        is_conflicting,
                        hover_points.clone(),
                    )
                })
            })
            .collect::<Vec<_>>()
    }

    /// The lock mark of the dynamic `dimension` that shows the constraint
    /// `id`.
    fn dynamic_dimension_glyph(
        &self,
        set: &ParametricConstraintSet,
        id: ConstraintId,
        dimension: Handle,
        view: &GlyphView,
    ) -> Option<GlyphPlacement> {
        let constraint = set.get(id)?;
        if !constraint.enabled || self.entity_temporarily_hidden(dimension) {
            return None;
        }
        let Some(document::EntityType::Dimension(entity)) =
            self.session.document.get_entity(dimension)
        else {
            return None;
        };
        let (anchor, outward) = crate::entities::dimension::dynamic_dimension_lock_anchor(
            &self.session.document,
            entity,
            self.display_settings.annotation_scale as f64,
        )?;
        let screen = view.project(anchor)?;
        let outward_screen = view.project(Vector3::new(
            anchor.x + outward.x,
            anchor.y + outward.y,
            anchor.z + outward.z,
        ))?;
        let direction = (outward_screen - screen).normalize_or(glam::Vec2::NEG_X);
        let point = view.on_canvas(screen);
        (point.x.is_finite() && point.y.is_finite()).then(|| {
            (
                id,
                point,
                direction.to_array(),
                DYNAMIC_DIMENSION_GLYPH.to_string(),
                false,
                Vec::new(),
            )
        })
    }

    /// Hit-tests screen point `p` (same coordinate space as `p_full` in the
    /// viewport click handler) against the memoised [`cached_glyph_placements`](Self::cached_glyph_placements)
    /// entries, so a click only registers where the pill is actually drawn —
    /// with no placement recompute on the mouse-move/click hot path.
    pub fn constraint_glyph_hit(
        &self,
        scope: ParametricScope,
        vp_size: (f32, f32),
        show_values: bool,
        display_mode: i16,
        bar_mode: i16,
        p: iced::Point,
    ) -> Option<ConstraintId> {
        // On unconstrained drawings there are no glyphs. Skip computing the
        // cache key: its visibility signature walks all selected and hidden
        // handles and otherwise repeats on every idle pointer movement.
        if self
            .parametric_constraint_set(scope)
            .is_none_or(|set| set.constraints.is_empty())
        {
            return None;
        }
        let entries =
            self.cached_glyph_placements(scope, vp_size, show_values, display_mode, bar_mode);
        let index = glyph_hit_test_entries(&entries, p)?;
        Some(entries[index].id)
    }

    /// Order-independent hash of the visibility sets that feed
    /// [`constraint_glyph_placements_screen`](Self::constraint_glyph_placements_screen).
    /// The dynamic pills filter `entity_temporarily_hidden` on EVERY display
    /// mode, so `preview_hidden`, `command_preview_hidden` and
    /// `hidden_dynamic_dimensions` are hashed UNCONDITIONALLY; `selected` and
    /// the hidden/shown override sets only affect the `should_display` filter
    /// when `display_mode & 2 != 0`, so they stay conditional (and the key
    /// stays shared across selection changes in the other modes).
    pub fn glyph_selection_signature(&self, display_mode: i16) -> u64 {
        fn item_hash(item: &impl Hash) -> u64 {
            let mut hasher = rustc_hash::FxHasher::default();
            item.hash(&mut hasher);
            hasher.finish()
        }
        // Order-independent single pass: per-item hashes combine
        // commutatively (wrapping add), so iteration order never matters;
        // one FxHasher over (combined, count) folds in the total length, no
        // alloc/sort on the hot hit path.
        let mut combined: u64 = 0;
        let mut count: u64 = 0;
        // Always-read hide sets: the dynamic-dimension pills consult these
        // whatever the display mode, so a stale signature here would serve a
        // pill for a just-hidden dimension (or hide a just-shown one).
        for item in self.previews.preview_hidden.iter() {
            combined = combined.wrapping_add(item_hash(item));
            count += 1;
        }
        for item in self.previews.command_preview_hidden.iter() {
            combined = combined.wrapping_add(item_hash(item));
            count += 1;
        }
        for item in self.parametrics.hidden_dynamic_dimensions.iter() {
            combined = combined.wrapping_add(item_hash(item));
            count += 1;
        }
        if display_mode & 2 != 0 {
            for item in self.session.selection_set.selected.iter() {
                combined = combined.wrapping_add(item_hash(item));
                count += 1;
            }
            for item in self.parametrics.hidden_parametric_constraints.iter() {
                combined = combined.wrapping_add(item_hash(item));
                count += 1;
            }
            for item in self.parametrics.shown_parametric_constraints.iter() {
                combined = combined.wrapping_add(item_hash(item));
                count += 1;
            }
        }
        let mut hasher = rustc_hash::FxHasher::default();
        combined.hash(&mut hasher);
        count.hash(&mut hasher);
        hasher.finish()
    }

    /// Memoised [`constraint_glyph_placements_screen`](Self::constraint_glyph_placements_screen),
    /// keyed by [`GlyphKey`]: the miss path calls the existing placements fn
    /// VERBATIM (no algorithm change), maps each tuple to a [`GlyphEntry`]
    /// with precomputed layout, and stores the `Arc<[GlyphEntry]>` in the
    /// Scene-owned single-slot memo. NaN filtering is the placements fn's own and is
    /// cached as-is. Camera/layout/selection state is read from `self`, so
    /// the `(scope, vp_size, show_values, display_mode, bar_mode)` signature
    /// stays identical to the stub's.
    ///
    /// Single-slot rationale: within one frame, view + hit-test + dwell +
    /// click all share the key (hits); across camera motion each frame misses
    /// once by design; across edits the stale single entry just misses — no
    /// leak possible (an unbounded map would orphan an entry per camera frame
    /// and per edit, since `cam_gen` is in the key).
    pub fn cached_glyph_placements(
        &self,
        scope: ParametricScope,
        vp_size: (f32, f32),
        show_values: bool,
        display_mode: i16,
        bar_mode: i16,
    ) -> std::sync::Arc<[GlyphEntry]> {
        let key = GlyphKey {
            scope,
            c_epoch: self.parametrics.constraints_epoch,
            g_epoch: self.epochs.geometry_epoch,
            cam_gen: self.epochs.camera_generation,
            active_vp: self.session.active_viewport,
            layout_is_model: self.session.current_layout == "Model",
            vp_bits: (vp_size.0.to_bits(), vp_size.1.to_bits()),
            show_values,
            disp: display_mode,
            bar: bar_mode,
            sel_sig: self.glyph_selection_signature(display_mode),
            // The dynamic pills anchor through `dynamic_dimension_lock_anchor`
            // with this scale — a CANNOSCALE change moves them, so it is keyed
            // (bitwise: NaN never occurs here, and distinct bit patterns must
            // miss rather than alias).
            annotation_scale: self.display_settings.annotation_scale.to_bits(),
        };
        if let Some((cached_key, cached_arc)) = self.caches.glyph_cache.borrow().as_ref() {
            if *cached_key == key {
                return std::sync::Arc::clone(cached_arc);
            }
        }
        let placements = self.constraint_glyph_placements_screen(
            scope,
            vp_size,
            show_values,
            display_mode,
            bar_mode,
        );
        let offsets = constraint_glyph_offsets(
            &placements
                .iter()
                .map(|(_, point, direction, label, _, _)| (*point, *direction, label.as_str()))
                .collect::<Vec<_>>(),
        );
        let entries: Vec<GlyphEntry> = placements
            .into_iter()
            .zip(offsets)
            .map(
                |((id, anchor, outward, label, conflicting, hover), tangent_dx)| {
                    let size = constraint_glyph_size(&label);
                    let (top_left, _) = constraint_glyph_box(anchor, outward, &label, tangent_dx);
                    GlyphEntry {
                        id,
                        anchor,
                        outward,
                        label: Arc::from(label),
                        conflicting,
                        hover: Arc::from(hover),
                        size,
                        tangent_dx,
                        top_left,
                    }
                },
            )
            .collect();
        let arc: Arc<[GlyphEntry]> = Arc::from(entries);
        *self.caches.glyph_cache.borrow_mut() = Some((key, Arc::clone(&arc)));
        arc
    }

    /// Handle remapping lives in each command that duplicates
    /// entities — `Scene::copy_entities`' `handle_map` (COPY/ARRAY/MIRROR,
    /// `src/scene/modify.rs`) and `OpenCADStudio::finalize_paste`'s own
    /// (clipboard paste, `src/app/command_driver.rs`) — rather than in one
    /// shared table, so each call site passes its own `handle_map` here
    /// after adding the duplicated entities.
    ///
    /// For every enabled constraint whose *every* referenced entity was
    /// duplicated (a constraint straddling a duplicated and a
    /// non-duplicated entity can't sensibly follow — only one side moved),
    /// adds an equivalent constraint over the new handles to the same
    /// scope, then triggers a solve for the newly duplicated geometry the
    /// same way any other edit would. A no-op when `handle_map` is empty or
    /// nothing constrained was duplicated.
    pub fn duplicate_parametric_constraints_for(
        &mut self,
        handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
    ) {
        if handle_map.is_empty() {
            return;
        }
        let mut to_add = Vec::new();
        for (scope_index, set) in self.session.parametric_constraints.iter().enumerate() {
            for c in &set.constraints {
                if !c.enabled || !c.refs.iter().all(|r| handle_map.contains_key(&r.entity)) {
                    continue;
                }
                let new_refs: Vec<ParametricRef> = c
                    .refs
                    .iter()
                    .map(|r| ParametricRef {
                        entity: handle_map[&r.entity],
                        marker: r.marker,
                    })
                    .collect();
                to_add.push((
                    scope_index,
                    c.kind,
                    new_refs,
                    c.driving_param.clone(),
                    c.axis_direction,
                ));
            }
        }
        if to_add.is_empty() {
            return;
        }
        let mut touched: Vec<Handle> = Vec::new();
        for (scope_index, kind, refs, driving_param, axis_direction) in to_add {
            touched.extend(refs.iter().map(|r| r.entity));
            let set = &mut self.session.parametric_constraints[scope_index];
            set.add(kind, refs, driving_param);
            if let Some(added) = set.constraints.last_mut() {
                added.axis_direction = axis_direction;
            }
        }
        touched.sort();
        touched.dedup();
        self.bump_constraints_epoch();
        let changes: Vec<(Handle, super::ChangeKind)> = touched
            .into_iter()
            .map(|h| (h, super::ChangeKind::Modified))
            .collect();
        self.bump_entities(&changes);
    }

    /// Every persistent constraint, in any scope, currently driven by the
    /// named parameter `name` — what the Named Parameters panel's "used by"
    /// column shows. `entities` is the constraint's own referenced handles
    /// (deduplicated; a two-point constraint on the same entity's own two
    /// markers would otherwise list it twice), not resolved against the
    /// live document — a caller wanting an entity's current type/position
    /// still needs `Scene::document.get_entity`.
    pub fn parameter_usage(&self, name: &str) -> Vec<ParameterUsage> {
        let mut out = Vec::new();
        for set in &self.session.parametric_constraints {
            for c in &set.constraints {
                let Some(DrivingValue::Named(n)) = &c.driving_param else {
                    continue;
                };
                if n != name {
                    continue;
                }
                let mut entities: Vec<Handle> = c.refs.iter().map(|r| r.entity).collect();
                entities.sort();
                entities.dedup();
                out.push(ParameterUsage {
                    scope: set.scope,
                    constraint_id: c.id,
                    kind: c.kind,
                    entities,
                });
            }
        }
        out
    }
}

/// One persistent constraint driven by a named parameter — [`Scene::parameter_usage`]'s
/// result type.
#[derive(Debug, Clone)]
pub struct ParameterUsage {
    pub scope: ParametricScope,
    pub constraint_id: ConstraintId,
    pub kind: ConstraintKind,
    pub entities: Vec<Handle>,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod two_lines_placement_tests;


/// Where preparing a save's copy of the drawing spends its time (PERF only).
struct SaveStages {
    last: Option<iced::time::Instant>,
    line: String,
}

impl SaveStages {
    fn new() -> Self {
        Self { last: crate::perf::enabled().then(iced::time::Instant::now), line: String::new() }
    }

    fn mark(&mut self, stage: &str) {
        if let Some(last) = self.last {
            use std::fmt::Write;
            let _ = write!(self.line, " {stage}={:.1}", last.elapsed().as_secs_f64() * 1000.0);
            self.last = Some(iced::time::Instant::now());
        }
    }

    fn report(&self) {
        if self.last.is_some() {
            crate::perf_record!("[perf] save-copy{}", self.line);
        }
    }
}
