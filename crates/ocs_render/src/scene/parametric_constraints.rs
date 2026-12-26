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
        let format = self.parametrics.constraint_name_format;
        // The text is stored in this drawing, so it takes this drawing's
        // units, also when another drawing is the one on screen.
        let thread_units = unit_context();
        set_unit_context(UnitContext::from_header(&self.session.document.header));
        let mut updates: Vec<(
            Handle,
            String,
            Option<(Vector3, Vector3)>,
            Option<Vec<Vector3>>,
            Option<(glam::DVec3, f64)>,
        )> = Vec::new();
        // A reference (driven) constraint's parameter follows the geometry.
        let mut followed: Vec<(String, f64)> = Vec::new();
        for set in &self.session.parametric_constraints {
            let model_table = set.local_parameters.is_empty();
            let table = if model_table {
                &self.session.named_parameters
            } else {
                &set.local_parameters
            };
            for (id, dimension) in &set.dimensions {
                let Some(constraint) = set.get(*id) else {
                    continue;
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
                        .get_entity(*dimension)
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
                    None => continue,
                };
                let annotational = self.dimension_is_annotational(*dimension);
                let decimals = angular.then(|| {
                    let style = match self.session.document.get_entity(*dimension) {
                        Some(document::EntityType::Dimension(d)) => d.base().style_name.clone(),
                        _ => String::new(),
                    };
                    angle_decimals(&self.session.document, Some(&style))
                });
                let angle_points = angular
                    .then(|| angular_follow_points(&self.session.document, constraint))
                    .flatten();
                updates.push((
                    *dimension,
                    dynamic_dimension_text(
                        &name,
                        value,
                        format,
                        reference,
                        source.as_deref(),
                        annotational,
                        decimals,
                    ),
                    // A radial dimension follows its own circle, not a pair
                    // of constraint points.
                    points.filter(|_| !radial),
                    angle_points,
                    radial_now,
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
        for (handle, text, points, angle_points, radial) in updates {
            let Some(document::EntityType::Dimension(mut dimension)) =
                self.session.document.get_entity(handle).cloned()
            else {
                continue;
            };
            let mut changed = false;
            if let Some((first, second)) = points {
                if dynamic_dimension_follow_points(&mut dimension, first, second) {
                    changed = true;
                }
            }
            if let Some(angle_points) = angle_points {
                if dynamic_dimension_follow_angle(&mut dimension, &angle_points) {
                    changed = true;
                }
            }
            if let Some((center, radius)) = radial {
                if dynamic_dimension_follow_radial(&mut dimension, center, radius) {
                    changed = true;
                }
            }
            if dimension.base().user_text.as_deref() != Some(text.as_str()) {
                crate::entities::dimension::set_dimension_text_override(
                    dimension.base_mut(),
                    Some(text),
                );
                changed = true;
            }
            if changed {
                changed_dimensions.push(document::EntityType::Dimension(dimension));
            }
        }
        if !changed_dimensions.is_empty() {
            self.update_entities(changed_dimensions);
        }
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
        use ocs_geom::geom2d::{
            infer_constraints_with_settings, Arc, Circle, ConstraintEndpoint, InferenceKind,
            InferenceSettings, InferredConstraint, Line, ParametricPrimitive,
        };
        struct Source {
            handle: Handle,
            primitive: ParametricPrimitive,
            whole: ParametricRef,
            endpoints: [ParametricRef; 2],
        }
        let mut sources = Vec::new();
        for handle in handles {
            match self.session.document.get_entity(*handle) {
                Some(document::EntityType::Line(line)) => sources.push(Source {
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
                Some(document::EntityType::Circle(circle)) => sources.push(Source {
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
                Some(document::EntityType::Arc(arc)) => sources.push(Source {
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
                        sources.push(Source {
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
                        sources.push(Source {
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
        let primitives: Vec<_> = sources.iter().map(|source| source.primitive).collect();
        let marker = |endpoint| match endpoint {
            ConstraintEndpoint::Start => 0usize,
            ConstraintEndpoint::End => 1usize,
        };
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
        let inference_settings = InferenceSettings {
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
        };
        let mut mapped: Vec<_> = infer_constraints_with_settings(&primitives, &inference_settings)
            .into_iter()
            .filter(|relation| {
                !matches!(relation, InferredConstraint::Coincident { first, second, .. }
                        if sources[*first].handle == sources[*second].handle)
            })
            .map(|relation| match relation {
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
            })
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
        if let Some(index) = self
            .session.parametric_constraints
            .iter()
            .position(|s| s.scope == scope)
        {
            &mut self.session.parametric_constraints[index]
        } else {
            self.session.parametric_constraints
                .push(ParametricConstraintSet::new(scope));
            self.session.parametric_constraints.last_mut().expect("just pushed")
        }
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
    ) -> Vec<(
        ConstraintId,
        iced::Point,
        [f32; 2],
        String,
        bool,
        Vec<iced::Point>,
    )> {
        let Some(set) = self.parametric_constraint_set(scope) else {
            return Vec::new();
        };
        if set.constraints.is_empty() {
            return Vec::new();
        }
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
            .flat_map(|c| {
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
                        let projected = crate::scene::pick::grip::project_rte(
                            glam::DVec3::new(hover_point.x, hover_point.y, hover_point.z),
                            view_rot,
                            eye,
                            bounds,
                        )?;
                        let point =
                            iced::Point::new(bounds.x + projected.x, bounds.y + projected.y);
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
                        let screen = crate::scene::pick::grip::project_rte(
                            glam::DVec3::new(anchor.x, anchor.y, anchor.z),
                            view_rot,
                            eye,
                            bounds,
                        )?;
                        let outward_screen = crate::scene::pick::grip::project_rte(
                            glam::DVec3::new(
                                anchor.x + outward.x,
                                anchor.y + outward.y,
                                anchor.z + outward.z,
                            ),
                            view_rot,
                            eye,
                            bounds,
                        )?;
                        let direction = (outward_screen - screen).normalize_or(glam::Vec2::NEG_Y);
                        let point = iced::Point::new(bounds.x + screen.x, bounds.y + screen.y);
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
            })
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
            let Some(constraint) = set.get(*id) else {
                continue;
            };
            if !constraint.enabled || self.entity_temporarily_hidden(*dimension) {
                continue;
            }
            let Some(document::EntityType::Dimension(entity)) =
                self.session.document.get_entity(*dimension)
            else {
                continue;
            };
            let Some((anchor, outward)) = crate::entities::dimension::dynamic_dimension_lock_anchor(
                &self.session.document,
                entity,
                self.display_settings.annotation_scale as f64,
            ) else {
                continue;
            };
            let project = |point: Vector3| {
                crate::scene::pick::grip::project_rte(
                    glam::DVec3::new(point.x, point.y, point.z),
                    view_rot,
                    eye,
                    bounds,
                )
            };
            let (Some(screen), Some(outward_screen)) = (
                project(anchor),
                project(Vector3::new(
                    anchor.x + outward.x,
                    anchor.y + outward.y,
                    anchor.z + outward.z,
                )),
            ) else {
                continue;
            };
            let direction = (outward_screen - screen).normalize_or(glam::Vec2::NEG_X);
            let point = iced::Point::new(bounds.x + screen.x, bounds.y + screen.y);
            if point.x.is_finite() && point.y.is_finite() {
                placements.push((
                    *id,
                    point,
                    direction.to_array(),
                    DYNAMIC_DIMENSION_GLYPH.to_string(),
                    false,
                    Vec::new(),
                ));
            }
        }
        placements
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
        let mut to_add: Vec<(
            usize,
            ConstraintKind,
            Vec<ParametricRef>,
            Option<DrivingValue>,
            Option<Vector3>,
        )> = Vec::new();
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
            self.session.parametric_constraints[scope_index].add(kind, refs, driving_param);
            self.session.parametric_constraints[scope_index]
                .constraints
                .last_mut()
                .expect("the copied constraint was just added")
                .axis_direction = axis_direction;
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
mod tests {
    use super::*;

    fn h(v: u64) -> Handle {
        Handle::new(v)
    }

    /// A dynamic dimension keeps its text at one size on screen: the view's
    /// zoom rewrites its size overrides. A picture stored for it (creating a
    /// dimensional constraint and a save both store one) was drawn at the
    /// earlier size, so it must not draw the dimension after the zoom, or the
    /// text keeps the old size while the lock mark is placed for the new one.
    #[test]
    fn a_zoom_drops_the_picture_of_a_dynamic_dimension() {
        use crate::entities::dim_override as ov;
        let mut scene = super::super::Scene::new();
        let mut line = document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(100.0, 0.0, 0.0),
        );
        line.common.handle = h(1);
        scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .unwrap();
        let dimension = crate::entities::dimension::build::linear::linear_dimension_entity(
            glam::DVec3::new(0.0, 0.0, 0.0),
            glam::DVec3::new(100.0, 0.0, 0.0),
            glam::DVec3::new(50.0, 20.0, 0.0),
            glam::DVec3::X,
            None,
        );
        let mut dimension = match dimension {
            document::EntityType::Dimension(dimension) => dimension,
            _ => panic!("the builder must return a dimension"),
        };
        dimension.base_mut().common.handle = h(2);
        dimension.base_mut().common.layer = DYNAMIC_DIMENSION_LAYER.to_string();
        scene
            .session.document
            .add_entity(document::EntityType::Dimension(dimension))
            .unwrap();
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        let id = set.add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
            Some(DrivingValue::Named("d1".to_string())),
        );
        set.dimensions.insert(id, h(2));
        scene.refresh_dynamic_dimension_texts();

        // (override scale, drawn from a picture, the picture's text height)
        let state = |scene: &super::super::Scene| {
            let entity = scene.session.document.get_entity(h(2)).expect("the dimension");
            let base = crate::entities::dimension::as_dimension(entity)
                .expect("a dimension")
                .base();
            let scale = ov::real(&base.common.extended_data, ov::DIMSCALE).expect("a scale");
            let from_picture =
                crate::entities::block_ref::entity_render_block_uses(&scene.session.document, entity, 1.0)
                    .iter()
                    .any(|block_use| block_use.active);
            let picture_text = scene
                .session.document
                .block_records
                .get(base.block_name.trim())
                .and_then(|record| {
                    record.entity_handles.iter().find_map(|handle| {
                        match scene.session.document.get_entity(*handle) {
                            Some(document::EntityType::Text(text)) => Some(text.height),
                            Some(document::EntityType::MText(text)) => Some(text.height),
                            _ => None,
                        }
                    })
                });
            (scale, from_picture, picture_text)
        };
        let zoom = |scene: &mut super::super::Scene, world_per_pixel: f32| {
            scene.view_state.last_world_per_pixel.set(world_per_pixel);
            scene.epochs.camera_generation += 1;
            scene.refresh_dynamic_dimension_scales(false);
        };

        zoom(&mut scene, 0.1);
        crate::scene::explode::bake_dimension_blocks(&mut scene.session.document);
        let (scale, from_picture, picture_text) = state(&scene);
        assert!(from_picture, "a stored picture draws the dimension");
        let picture_text = picture_text.expect("the picture holds the text");
        // 12 px at 0.1 units per pixel.
        assert!(
            (picture_text - 1.2).abs() < 1e-6,
            "picture text {picture_text}"
        );

        // The same view again: nothing changed, the picture stays.
        zoom(&mut scene, 0.1);
        let (same_scale, from_picture, _) = state(&scene);
        assert!((same_scale - scale).abs() < 1e-9);
        assert!(from_picture, "an unchanged view keeps the picture");

        // Zoomed out five times: the override follows, the picture does not.
        zoom(&mut scene, 0.5);
        let (zoomed_scale, from_picture, _) = state(&scene);
        assert!(
            (zoomed_scale / scale - 5.0).abs() < 1e-6,
            "scale {scale} -> {zoomed_scale}"
        );
        assert!(
            !from_picture,
            "the picture drawn for the earlier view must not draw the dimension"
        );

        // A picture stored now is drawn at the size of this view.
        crate::scene::explode::bake_dimension_blocks(&mut scene.session.document);
        let (_, from_picture, picture_text) = state(&scene);
        assert!(from_picture);
        let picture_text = picture_text.expect("the picture holds the text");
        assert!(
            (picture_text - 6.0).abs() < 1e-5,
            "picture text {picture_text}"
        );
    }

    /// The label a dynamic constraint shows is this function's output, and
    /// nothing else in the suite reads it: pin every form the name-format
    /// variable and the constraint's own state can select.
    #[test]
    fn the_dynamic_label_shows_the_name_and_value_the_format_variable_selects() {
        // Name and value, with the value's trailing zeros dropped.
        assert_eq!(
            dynamic_dimension_text("d9", 80.0, 2, false, None, false, None),
            "d9=80"
        );
        assert_eq!(
            dynamic_dimension_text("d1", 111.80339887498948, 2, false, None, false, None),
            "d1=111.8034"
        );
        // A whole hundred keeps its digits: trimming zeros stops at the point.
        assert_eq!(
            dynamic_dimension_text("d1", 100.0, 2, false, None, false, None),
            "d1=100"
        );
        // A zero span shows a zero.
        assert_eq!(
            dynamic_dimension_text("d1", 0.0, 2, false, None, false, None),
            "d1=0"
        );
        // An angle shows at angular precision, within one turn.
        assert_eq!(
            dynamic_dimension_text("ang1", 370.0, 2, false, None, false, Some(0)),
            "ang1=10"
        );
        // The name alone, and the value alone.
        assert_eq!(
            dynamic_dimension_text("d1", 40.0, 0, false, None, false, None),
            "d1"
        );
        assert_eq!(
            dynamic_dimension_text("d1", 40.0, 1, false, None, false, None),
            "40"
        );
    }

    /// A reference constraint, a formula and an annotational dimension each
    /// wear their own form of the same label.
    #[test]
    fn the_dynamic_label_marks_a_reference_a_formula_and_an_annotational_dimension() {
        // A reference (driven) constraint's label sits in parentheses.
        assert_eq!(
            dynamic_dimension_text("d1", 40.0, 2, true, None, false, None),
            "(d1=40)"
        );
        // A parameter defined by a formula shows the formula.
        assert_eq!(
            dynamic_dimension_text("len", 200.0, 2, false, Some("d1*2"), false, None),
            "fx: len=d1*2"
        );
        // A number typed as the expression is a value, not a formula.
        assert_eq!(
            dynamic_dimension_text("d1", 40.0, 2, false, Some("40.5"), false, None),
            "d1=40"
        );
        // An annotational dimension keeps four decimals.
        assert_eq!(
            dynamic_dimension_text("d1", 100.0, 2, false, None, true, None),
            "d1=100.0000"
        );
    }

    /// A reference constraint's label is the span its geometry has now, and
    /// the post-edit path rebuilds it from the constraint's own references
    /// rather than from the dimension entity's stored points.
    #[test]
    fn a_reference_label_shows_the_span_the_geometry_now_has() {
        let mut scene = super::super::Scene::new();
        scene.parametrics.constraint_name_format = 2;
        // Off-axis, so the span after the move reads 100 only vertically;
        // across X it is 60.
        let mut line = document::entities::Line::from_points(
            Vector3::new(700.0, 200.0, 0.0),
            Vector3::new(740.0, 240.0, 0.0),
        );
        line.common.handle = h(1);
        scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .unwrap();
        let dimension = crate::entities::dimension::build::linear::linear_dimension_entity(
            glam::DVec3::new(700.0, 200.0, 0.0),
            glam::DVec3::new(740.0, 240.0, 0.0),
            glam::DVec3::new(740.0, 260.0, 0.0),
            glam::DVec3::Y,
            None,
        );
        let mut dimension = match dimension {
            document::EntityType::Dimension(dimension) => dimension,
            _ => panic!("the builder must return a dimension"),
        };
        dimension.base_mut().common.handle = h(2);
        // The layer the editor puts a dynamic dimension on; anywhere else it
        // reads as annotational and prints four decimals.
        dimension.base_mut().common.layer = DYNAMIC_DIMENSION_LAYER.to_string();
        scene
            .session.document
            .add_entity(document::EntityType::Dimension(dimension))
            .unwrap();
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        let id = set.add(
            ConstraintKind::DistanceY,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
            Some(DrivingValue::Named("d1".to_string())),
        );
        // A reference (driven) constraint follows the geometry it measures.
        set.constraints
            .iter_mut()
            .find(|constraint| constraint.id == id)
            .expect("the constraint was just added")
            .enabled = false;
        set.dimensions.insert(id, h(2));

        scene.refresh_dynamic_dimension_texts();
        let label = |scene: &super::super::Scene| {
            scene
                .session.document
                .get_entity(h(2))
                .and_then(crate::entities::dimension::as_dimension)
                .expect("the dimension is still there")
                .base()
                .user_text
                .clone()
                .expect("the routine writes the label")
        };
        let before = label(&scene);
        assert_eq!(before, "(d1=40)");

        let mut moved = scene
            .session.document
            .get_entity(h(1))
            .cloned()
            .expect("the line is there");
        match &mut moved {
            document::EntityType::Line(line) => line.end = Vector3::new(760.0, 300.0, 0.0),
            other => panic!("the entity under the drag must be the line, found {other:?}"),
        }
        // The edit path itself rewrites the label; no second call needed.
        scene.update_entity(moved);
        let after = label(&scene);
        assert_eq!(after, "(d1=100)");
    }

    #[test]
    fn glyph_placement_points_away_from_its_geometry() {
        let mut document = document::Document::new();
        let mut line = document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        );
        line.common.handle = h(1);
        document
            .add_entity(document::EntityType::Line(line))
            .unwrap();
        let mut circle = document::entities::Circle::from_center_radius(Vector3::ZERO, 5.0);
        circle.common.handle = h(2);
        document
            .add_entity(document::EntityType::Circle(circle))
            .unwrap();
        let mut polyline = document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(10.0, 0.0),
        ]);
        polyline.common.handle = h(3);
        document
            .add_entity(document::EntityType::LwPolyline(polyline))
            .unwrap();

        let constraint = |reference| ParametricConstraint {
            id: 0,
            kind: ConstraintKind::Fixed,
            refs: vec![reference],
            driving_param: None,
            enabled: true,
            native_origin: None,
            rigid_points: Vec::new(),
            distance_direction_type: 0,
            distance_direction: None,
            axis_direction: None,
            angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
        };
        let (anchor, direction) =
            glyph_placement(&document, &constraint(ParametricRef::whole(h(1)))).unwrap();
        assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
        assert_eq!(direction, Vector3::new(0.0, 10.0, 0.0));
        let (anchor, direction) =
            glyph_placement(&document, &constraint(ParametricRef::point(h(1), 0))).unwrap();
        assert_eq!(anchor, Vector3::ZERO);
        assert_eq!(direction, Vector3::new(-5.0, 0.0, 0.0));
        let (anchor, direction) =
            glyph_placement(&document, &constraint(ParametricRef::center(h(2)))).unwrap();
        assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
        assert_eq!(direction, Vector3::new(5.0, 0.0, 0.0));
        let (anchor, direction) =
            glyph_placement(&document, &constraint(ParametricRef::segment(h(3), 0))).unwrap();
        assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
        assert_eq!(direction, Vector3::new(0.0, 10.0, 0.0));

        let mut tangent_line = document::entities::Line::from_points(
            Vector3::new(-10.0, 5.0, 0.0),
            Vector3::new(10.0, 5.0, 0.0),
        );
        tangent_line.common.handle = h(4);
        document
            .add_entity(document::EntityType::Line(tangent_line))
            .unwrap();
        let relation = |id, kind, refs| ParametricConstraint {
            id,
            kind,
            refs,
            driving_param: None,
            enabled: true,
            native_origin: None,
            rigid_points: Vec::new(),
            distance_direction_type: 0,
            distance_direction: None,
            axis_direction: None,
            angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
        };
        let tangent = relation(
            1,
            ConstraintKind::Tangent,
            vec![ParametricRef::whole(h(4)), ParametricRef::whole(h(2))],
        );
        assert_eq!(
            glyph_placement(&document, &tangent).unwrap().0,
            Vector3::new(0.0, 5.0, 0.0)
        );

        let mut rectangle = document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(4.0, 0.0),
            document::types::Vector2::new(4.0, 2.0),
            document::types::Vector2::new(0.0, 2.0),
        ]);
        rectangle.common.handle = h(5);
        rectangle.is_closed = true;
        document
            .add_entity(document::EntityType::LwPolyline(rectangle))
            .unwrap();
        let parallel = glyph_placements(
            &document,
            &relation(
                2,
                ConstraintKind::Parallel,
                vec![
                    ParametricRef::segment(h(5), 0),
                    ParametricRef::segment(h(5), 2),
                ],
            ),
        );
        assert_eq!(parallel.len(), 2);
        assert_eq!(parallel[0].0, Vector3::new(2.0, 0.0, 0.0));
        assert_eq!(parallel[1].0, Vector3::new(2.0, 2.0, 0.0));
        let perpendicular = relation(
            3,
            ConstraintKind::Perpendicular,
            vec![
                ParametricRef::segment(h(5), 3),
                ParametricRef::segment(h(5), 2),
            ],
        );
        assert_eq!(
            glyph_placement(&document, &perpendicular).unwrap().0,
            Vector3::new(0.0, 2.0, 0.0)
        );
    }

    #[test]
    fn polyline_constraint_hover_builds_only_the_referenced_segment() {
        let mut scene = super::super::Scene::new();
        let handle = scene.add_entity(document::EntityType::LwPolyline(
            document::entities::LwPolyline::from_points(vec![
                document::types::Vector2::new(0.0, 0.0),
                document::types::Vector2::new(4.0, 0.0),
                document::types::Vector2::new(4.0, 2.0),
            ]),
        ));

        scene.set_constraint_hover_highlights(&[ParametricRef::segment(handle, 1)]);

        assert!(scene.highlights.constraint_hover_highlights.is_empty());
        assert_eq!(scene.highlights.constraint_hover_wires.len(), 1);
        let wire = &scene.highlights.constraint_hover_wires[0];
        let points: Vec<_> = wire
            .points
            .iter()
            .zip(wire.points_low.iter())
            .map(|(high, low)| {
                [
                    high[0] as f64 + low[0] as f64,
                    high[1] as f64 + low[1] as f64,
                    high[2] as f64 + low[2] as f64,
                ]
            })
            .collect();
        assert_eq!(points, vec![[4.0, 0.0, 0.0], [4.0, 2.0, 0.0]]);
    }

    #[test]
    fn add_assigns_increasing_ids_and_get_finds_them() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let a = set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(1))],
            None,
        );
        let b = set.add(
            ConstraintKind::Distance,
            vec![ParametricRef::whole(h(1))],
            Some(DrivingValue::Literal(25.0)),
        );
        assert_ne!(a, b);
        assert_eq!(set.get(a).unwrap().kind, ConstraintKind::Horizontal);
        assert_eq!(
            set.get(b).unwrap().driving_param,
            Some(DrivingValue::Literal(25.0))
        );
    }

    #[test]
    fn remove_drops_only_the_matching_id() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let a = set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(1))],
            None,
        );
        let b = set.add(
            ConstraintKind::Vertical,
            vec![ParametricRef::whole(h(2))],
            None,
        );
        assert!(set.remove(a));
        assert!(
            !set.remove(a),
            "removing twice should report nothing removed the second time"
        );
        assert!(set.get(a).is_none());
        assert!(set.get(b).is_some());
    }

    #[test]
    fn constraints_touching_finds_entity_regardless_of_marker() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
            None,
        );
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(3))],
            None,
        );

        let touching_1: Vec<_> = set.constraints_touching(h(1)).collect();
        assert_eq!(touching_1.len(), 1);
        let touching_3: Vec<_> = set.constraints_touching(h(3)).collect();
        assert_eq!(touching_3.len(), 1);
        assert_eq!(set.constraints_touching(h(99)).count(), 0);
    }

    #[test]
    fn constraints_touching_skips_disabled() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let id = set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(1))],
            None,
        );
        set.constraints
            .iter_mut()
            .find(|c| c.id == id)
            .unwrap()
            .enabled = false;
        assert_eq!(set.constraints_touching(h(1)).count(), 0);
    }

    #[test]
    fn constraints_referencing_counts_disabled_and_each_constraint_once() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let id = set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::whole(h(1)), ParametricRef::whole(h(1))],
            None,
        );
        set.constraints
            .iter_mut()
            .find(|c| c.id == id)
            .unwrap()
            .enabled = false;
        // One constraint may name an entity on both sides of a third ref.
        set.add(
            ConstraintKind::DistanceDirected,
            vec![
                ParametricRef::whole(h(1)),
                ParametricRef::whole(h(2)),
                ParametricRef::whole(h(1)),
            ],
            None,
        );
        let kinds: Vec<_> = set
            .constraints_referencing(h(1))
            .map(|constraint| constraint.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![ConstraintKind::Coincident, ConstraintKind::DistanceDirected]
        );
        assert_eq!(set.constraints_touching(h(1)).count(), 1);
    }

    #[test]
    fn cloned_set_rebuilds_touch_index_after_refs_rewrite() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
            None,
        );
        // Populate the reverse index on the original.
        assert_eq!(set.constraints_touching(h(2)).count(), 1);

        // Save Block As (app/block_editor.rs) clones live sets, rewrites
        // refs[].entity in place (constraint count unchanged), then installs
        // the clone as the live set.
        let mut clone = set.clone();
        for constraint in &mut clone.constraints {
            for reference in &mut constraint.refs {
                if reference.entity == h(2) {
                    reference.entity = h(9);
                }
            }
        }

        assert_eq!(clone.constraints_touching(h(9)).count(), 1);
        assert_eq!(
            clone.constraints_touching(h(2)).count(),
            0,
            "the clone must not answer for the pre-rewrite handle"
        );
        // The original's index is untouched by the clone's rewrite.
        assert_eq!(set.constraints_touching(h(2)).count(), 1);
        assert_eq!(set.constraints_touching(h(9)).count(), 0);
    }

    #[test]
    fn connected_handles_cache_misses_on_enabled_swap_of_equal_count() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let a = set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 0)],
            None,
        );
        let b = set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(3), 0), ParametricRef::point(h(4), 0)],
            None,
        );
        set.constraints
            .iter_mut()
            .find(|c| c.id == b)
            .unwrap()
            .enabled = false;

        assert_eq!(
            set.connected_handles(&[h(1)], true),
            vec![h(1), h(2)],
            "baseline: only constraint A reaches from the seed"
        );

        // Properties-panel toggles between drags: disable A, enable B — same
        // enabled count, different reachable component. The memo must miss.
        set.constraints
            .iter_mut()
            .find(|c| c.id == a)
            .unwrap()
            .enabled = false;
        set.constraints
            .iter_mut()
            .find(|c| c.id == b)
            .unwrap()
            .enabled = true;

        assert_eq!(
            set.connected_handles(&[h(1)], true),
            vec![h(1)],
            "equal-count enable swap must recompute, not serve the stale component"
        );
    }

    #[test]
    fn remove_all_touching_drops_every_constraint_referencing_the_entity() {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        let coincident = set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
            None,
        );
        let horizontal_other = set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(3))],
            None,
        );

        let removed = set.remove_all_touching(h(1));
        assert_eq!(removed, vec![coincident]);
        assert!(set.get(coincident).is_none());
        assert!(
            set.get(horizontal_other).is_some(),
            "unrelated entity's constraint must survive"
        );
    }

    #[test]
    fn glyph_hit_test_entries_matches_precomputed_boxes() {
        let mut scene = super::super::Scene::new();
        let scope = ParametricScope::ModelSpace;
        let line = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(-1.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
            ),
        ));
        scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let id = scene.parametric_constraint_set_mut(scope).add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        scene.note_parametric_constraint_applied(scope, id, 3);
        let vp = (800.0_f32, 600.0_f32);
        let entries = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(!entries.is_empty(), "fixture must yield glyphs");
        // A click at the centre of the precomputed box must hit that entry,
        // using the cached layout only (no offset recompute).
        let centre = iced::Point::new(
            entries[0].top_left.x + entries[0].size.width * 0.5,
            entries[0].top_left.y + entries[0].size.height * 0.5,
        );
        assert_eq!(super::glyph_hit_test_entries(&entries, centre), Some(0));
        // Far away from every box must miss.
        assert_eq!(
            super::glyph_hit_test_entries(&entries, iced::Point::new(-5000.0, -5000.0)),
            None
        );
        // `constraint_glyph_hit` must agree with the cached entries (it reuses
        // the cache rather than recomputing placements).
        assert_eq!(
            scene.constraint_glyph_hit(scope, vp, true, 3, 4095, centre),
            Some(entries[0].id)
        );
    }

    #[test]
    fn cached_glyph_placements_hit_returns_same_arc() {
        let mut scene = super::super::Scene::new();
        let scope = ParametricScope::ModelSpace;
        let line = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(-1.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
            ),
        ));
        scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let id = scene.parametric_constraint_set_mut(scope).add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        scene.note_parametric_constraint_applied(scope, id, 3);
        let vp = (800.0_f32, 600.0_f32);
        let first = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        let second = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            !first.is_empty(),
            "fixture must yield at least one glyph placement"
        );
        assert!(
            std::sync::Arc::ptr_eq(&first, &second),
            "identical key inputs must return the same cached Arc"
        );
    }

    #[test]
    fn cached_glyph_placements_invalidated_by_metadata_edit() {
        let mut scene = super::super::Scene::new();
        let scope = ParametricScope::ModelSpace;
        let line = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(-1.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
            ),
        ));
        scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let id = scene.parametric_constraint_set_mut(scope).add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        scene.note_parametric_constraint_applied(scope, id, 3);
        let vp = (800.0_f32, 600.0_f32);
        let before = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            !before.is_empty(),
            "fixture must yield at least one glyph placement"
        );
        // NOTE: no production set_enabled/toggle_enabled method exists (grep:
        // `enabled` is only written in `add()`, DWG import, and tests), so the
        // metadata edit goes through the REAL production Scene-level toggle
        // used by draw/update paths — hiding the geometric constraint — which
        // Task 2 must wire to an epoch bump. Not a direct field write.
        scene.set_parametric_constraint_visibility(scope, None, false, false);
        let after = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            !std::sync::Arc::ptr_eq(&before, &after),
            "metadata edit must invalidate the cache (new Arc)"
        );
        assert!(
            after.is_empty(),
            "output must reflect the edit: hidden constraint yields no glyphs"
        );
        // A selection change must also miss when `display_mode & 2 != 0`
        // (sel_sig is part of the key): restore, warm, then reselect.
        scene.set_parametric_constraint_visibility(scope, None, false, true);
        let restored = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            !restored.is_empty(),
            "restored constraint must yield glyphs again"
        );
        let reselected_warm = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            std::sync::Arc::ptr_eq(&restored, &reselected_warm),
            "identical key inputs must return the same cached Arc"
        );
        scene.session.selection_set.selected.insert(line);
        let reselected = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
        assert!(
            !std::sync::Arc::ptr_eq(&reselected_warm, &reselected),
            "selection change must invalidate the cache (new Arc)"
        );
    }

    #[test]
    /// The center grip drives the center; the start, end and midpoint grips
    /// reshape the arc, so they drive the whole curve and a paired Equal or
    /// Symmetric follows the new radius and sweep.
    fn arc_grips_drive_center_or_the_whole_arc() {
        let handle = h(8);
        let arc = document::EntityType::Arc(document::entities::Arc::from_coords(
            0.0,
            0.0,
            0.0,
            5.0,
            0.0,
            std::f64::consts::PI,
        ));

        assert_eq!(
            grip_solve_anchor_refs(&arc, handle, 0),
            vec![ParametricRef::center(handle)]
        );
        for grip in 1..=3 {
            assert_eq!(
                grip_solve_anchor_refs(&arc, handle, grip),
                vec![ParametricRef::whole(handle)],
                "grip {grip}"
            );
        }
        assert_eq!(grip_solve_anchor_refs(&arc, handle, 4), Vec::new());
    }

    #[test]
    fn parameter_usage_finds_every_constraint_driven_by_the_named_parameter() {
        let mut scene = super::super::Scene::new();
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Distance,
                vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
                Some(DrivingValue::Named("gap".to_string())),
            );
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Radius,
                vec![ParametricRef::whole(h(2))],
                Some(DrivingValue::Named("gap".to_string())),
            );
        // Unrelated: a literal-driven constraint and one driven by a
        // different name must not show up.
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Radius,
                vec![ParametricRef::whole(h(3))],
                Some(DrivingValue::Literal(5.0)),
            );
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Distance,
                vec![ParametricRef::point(h(4), 0), ParametricRef::point(h(4), 1)],
                Some(DrivingValue::Named("other".to_string())),
            );

        let usage = scene.parameter_usage("gap");
        assert_eq!(
            usage.len(),
            2,
            "exactly the two constraints driven by 'gap', got {usage:?}"
        );
        assert!(usage
            .iter()
            .any(|u| u.kind == ConstraintKind::Distance && u.entities == vec![h(1)]));
        assert!(usage
            .iter()
            .any(|u| u.kind == ConstraintKind::Radius && u.entities == vec![h(2)]));

        assert_eq!(scene.parameter_usage("nonexistent").len(), 0);
    }

    #[test]
    fn parameter_usage_searches_every_scope_not_just_model_space() {
        let mut scene = super::super::Scene::new();
        let block = h(99);
        scene
            .parametric_constraint_set_mut(ParametricScope::Block(block))
            .add(
                ConstraintKind::Radius,
                vec![ParametricRef::whole(h(1))],
                Some(DrivingValue::Named("r".to_string())),
            );
        let usage = scene.parameter_usage("r");
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].scope, ParametricScope::Block(block));
    }

    #[test]
    fn parameter_usage_deduplicates_an_entity_referenced_by_two_markers() {
        let mut scene = super::super::Scene::new();
        // A Distance constraint whose two points are both on the same
        // entity (e.g. a line's own start and end) must list that entity
        // once, not twice.
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Distance,
                vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
                Some(DrivingValue::Named("len".to_string())),
            );
        let usage = scene.parameter_usage("len");
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].entities, vec![h(1)]);
    }

    #[test]
    fn automatic_inference_maps_relations_and_skips_existing_constraints() {
        let mut scene = super::super::Scene::new();
        let first = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(5.0, 0.0, 0.0),
            ),
        ));
        let second = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(5.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            ),
        ));
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Horizontal,
                vec![ParametricRef::whole(first)],
                None,
            );

        let inferred = scene.inferred_parametric_constraints(
            ParametricScope::ModelSpace,
            &[first, second],
            &crate::scene::auto_constrain::AutoConstrainSettings::default(),
        );

        assert!(!inferred.iter().any(|(kind, refs)| {
            *kind == ConstraintKind::Horizontal && *refs == [ParametricRef::whole(first)]
        }));
        assert!(inferred.iter().any(|(kind, refs)| {
            *kind == ConstraintKind::Horizontal && *refs == [ParametricRef::whole(second)]
        }));
        assert!(inferred
            .iter()
            .any(|(kind, _)| *kind == ConstraintKind::Coincident));
        assert!(!inferred
            .iter()
            .any(|(kind, _)| *kind == ConstraintKind::Colinear));
    }

    #[test]
    fn visibility_toggles_geometric_and_dimensional_independently() {
        let mut scene = super::super::Scene::new();
        let line = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(5.0, 0.0, 0.0),
            ),
        ));
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        let geometric = set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        let dimensional = set.add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
            Some(DrivingValue::Literal(5.0)),
        );

        assert_eq!(
            scene.set_parametric_constraint_visibility(
                ParametricScope::ModelSpace,
                None,
                false,
                false,
            ),
            1
        );
        assert!(!scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, geometric));
        assert!(scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, dimensional));
    }

    #[test]
    fn constraint_display_distinguishes_loaded_created_and_explicit_visibility() {
        let mut scene = super::super::Scene::new();
        let scope = ParametricScope::ModelSpace;
        let id = scene.parametric_constraint_set_mut(scope).add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(1))],
            None,
        );
        assert!(!scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            false,
            3,
            4095
        ));
        assert!(scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            true,
            2,
            4095
        ));
        assert!(!scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            true,
            1,
            4095
        ));
        scene.note_parametric_constraint_applied(scope, id, 1);
        assert!(scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            false,
            0,
            4095
        ));
        scene.set_parametric_constraint_visibility(scope, None, false, false);
        assert!(!scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            true,
            3,
            4095
        ));
        scene.set_parametric_constraint_visibility(scope, None, false, true);
        assert!(scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            false,
            0,
            4095
        ));
        scene.note_parametric_constraint_applied(scope, id, 0);
        assert!(!scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            false,
            3,
            4095
        ));
        assert!(scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            true,
            2,
            4095
        ));
    }

    #[test]
    fn hidden_constraint_stays_hidden_when_related_entity_is_selected() {
        let mut scene = super::super::Scene::new();
        let scope = ParametricScope::ModelSpace;
        let id = scene.parametric_constraint_set_mut(scope).add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(h(1))],
            None,
        );
        scene.parametrics.hidden_parametric_constraints.insert((scope, id));

        assert!(!scene.should_display_parametric_constraint(
            scope,
            id,
            ConstraintKind::Horizontal,
            true,
            2,
            4095
        ));
    }

    #[test]
    fn hover_geometry_keeps_a_bulged_polyline_segment_curved() {
        let mut document = document::Document::new();
        let mut polyline = document::entities::LwPolyline::new();
        polyline.common.handle = h(1);
        polyline.vertices = vec![
            document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
            document::entities::LwVertex::from_coords(10.0, 0.0),
        ];
        document
            .add_entity(document::EntityType::LwPolyline(polyline))
            .unwrap();

        assert!(matches!(
            constraint_reference_curve_xy(&document, ParametricRef::segment(h(1), 0)),
            Some(ocs_geom::geom2d::Curve::Arc(_))
        ));
    }

    #[test]
    fn curve_pick_uses_the_bulged_segment_instead_of_its_chord() {
        let mut scene = super::super::Scene::new();
        let mut polyline = document::entities::LwPolyline::new();
        polyline.vertices = vec![
            document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
            document::entities::LwVertex::from_coords(10.0, 0.0),
            document::entities::LwVertex::from_coords(0.0, -4.0),
        ];
        let handle = scene.add_entity(document::EntityType::LwPolyline(polyline));

        assert_eq!(
            parametric_curve_ref_for_pick(
                &scene.session.document,
                ParametricScope::ModelSpace,
                handle,
                Vector3::new(5.0, -5.0, 0.0),
            ),
            Some(ParametricRef::segment(handle, 0))
        );
    }

    #[test]
    fn move_expansion_follows_only_coincident_relations() {
        let mut scene = super::super::Scene::new();
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 0)],
            None,
        );
        set.add(
            ConstraintKind::PointOnCurve,
            vec![ParametricRef::point(h(2), 0), ParametricRef::whole(h(3))],
            None,
        );
        set.add(
            ConstraintKind::Parallel,
            vec![ParametricRef::whole(h(3)), ParametricRef::whole(h(4))],
            None,
        );

        assert_eq!(
            scene.parametric_connected_handles(ParametricScope::ModelSpace, &[h(1)], false),
            vec![h(1), h(2), h(3)]
        );
    }

    #[test]
    fn duplicating_an_axis_constraint_keeps_its_direction() {
        let mut scene = super::super::Scene::new();
        let line = |y| {
            document::EntityType::Line(document::entities::Line::from_points(
                Vector3::new(0.0, y, 0.0),
                Vector3::new(4.0, y + 1.0, 0.0),
            ))
        };
        let source = scene.add_entity(line(0.0));
        let copied = scene.add_entity(line(10.0));
        let direction = Vector3::new(3.0, 4.0, 0.0);
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add_axis_constraint(
                ConstraintKind::Horizontal,
                vec![ParametricRef::whole(source)],
                direction,
            );
        let mut handle_map = rustc_hash::FxHashMap::default();
        handle_map.insert(source, copied);

        scene.duplicate_parametric_constraints_for(&handle_map);

        let constraints = &scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap()
            .constraints;
        assert_eq!(constraints.len(), 2);
        assert_eq!(constraints[1].refs, vec![ParametricRef::whole(copied)]);
        assert_eq!(constraints[1].axis_direction, Some(direction.normalize()));
    }
}

#[cfg(test)]
mod two_lines_placement_tests {
    use super::two_lines_placement;
    use glam::DVec3;

    fn p(x: f64, y: f64) -> DVec3 {
        DVec3::new(x, y, 0.0)
    }

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1.0e-2
    }

    // Measured on the reference: first line (200,0)-(300,0) picked at its
    // midpoint, the second line as listed, and where it ended up.
    #[test]
    fn follows_the_reference_measurements() {
        let first = [p(200.0, 0.0), p(300.0, 0.0)];
        let pick = p(250.0, 0.0);
        let cases = [
            (
                [p(0.0, 0.0), p(100.0, 50.0)],
                [p(0.0, -111.803), p(111.803, -111.803)],
            ),
            (
                [p(0.0, 40.0), p(100.0, 90.0)],
                [p(0.0, 147.58), p(111.803, 147.58)],
            ),
            (
                [p(100.0, 0.0), p(200.0, 50.0)],
                [p(100.0, -67.08), p(211.803, -67.08)],
            ),
            (
                [p(-100.0, 0.0), p(0.0, 50.0)],
                [p(-100.0, -156.52), p(11.803, -156.52)],
            ),
            (
                [p(0.0, 0.0), p(200.0, 100.0)],
                [p(0.0, -111.8), p(223.607, -111.8)],
            ),
            (
                [p(0.0, 0.0), p(79.0569, 79.0569)],
                [p(0.0, -176.78), p(111.803, -176.78)],
            ),
            (
                [p(0.0, 0.0), p(100.0, -50.0)],
                [p(0.0, -111.8), p(111.803, -111.8)],
            ),
            (
                [p(100.0, 50.0), p(0.0, 0.0)],
                [p(100.0, 111.8), p(-11.803, 111.8)],
            ),
            (
                [p(0.0, 20.0), p(100.0, 70.0)],
                [p(0.0, 129.69), p(111.803, 129.69)],
            ),
        ];
        for (second, expected) in cases {
            let placed = two_lines_placement(first, pick, second).expect("a placement");
            assert!(
                close(placed[0], expected[0]) && close(placed[1], expected[1]),
                "{second:?} -> {placed:?}, expected {expected:?}"
            );
        }
        // The first line picked near its end: the distance grows with it.
        let placed =
            two_lines_placement(first, p(290.0, 0.0), [p(0.0, 0.0), p(100.0, 50.0)]).unwrap();
        assert!(close(placed[0], p(0.0, -129.69)));
        // A slanted first line: the second line's start keeps its place along it.
        let placed = two_lines_placement(
            [p(500.0, 300.0), p(600.0, 350.0)],
            p(550.0, 325.0),
            [p(400.0, 300.0), p(500.0, 300.0)],
        )
        .unwrap();
        assert!(
            close(placed[0], p(408.82, 282.36)) && close(placed[1], p(498.26, 327.08)),
            "{placed:?}"
        );
    }
}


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
