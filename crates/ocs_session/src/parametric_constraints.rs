//! The drawing's parametric constraints: the constraint data, the sets
//! each scope holds, and the reference points constraints attach to.

use crate::named_parameters::DrivingValue;
use document::types::{Handle, Vector3};
use std::hash::Hash;
pub use crate::entities::dimension::{is_dynamic_dimension_layer, DYNAMIC_DIMENSION_LAYER};

/// One endpoint a constraint attaches to: an entity plus which sub-element
/// of it.
///
/// Reuses the GsMarker convention `AssocDimensionReference::main_gs_marker`
/// already carries for associative-dimension endpoints
/// (`src/scene/dimension_assoc.rs`), rather than inventing a second
/// sub-element addressing scheme: `marker` indexes into
/// [`dimension_assoc::source_points`](crate::entities::dimension::source_points::source_points)'s
/// ordered per-entity-type point list when non-negative (0/1 = a line's
/// start/end, ...), or names a special case when negative (-3 = a
/// circle/arc's center; -2 = a bounded curve's midpoint). Polyline segment
/// segment-midpoint, and curved-segment-center references use private
/// negative ranges so they stay distinct from vertex markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParametricRef {
    pub entity: Handle,
    /// `None` addresses the entity as a whole — what a Radius, Length, or
    /// whole-curve constraint (Parallel, Perpendicular, Equal, Horizontal,
    /// Vertical) needs; a point-level constraint (Coincident, Distance
    /// between two points, Angle at a shared vertex) sets `Some(marker)`.
    pub marker: Option<i32>,
}

const POLYLINE_SEGMENT_MARKER_BASE: i32 = -1_000_000;
const POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE: i32 = -2_000_000;
const POLYLINE_SEGMENT_CENTER_MARKER_BASE: i32 = -3_000_000;
const ELLIPSE_MAJOR_AXIS_MARKER: i32 = -4;
const ELLIPSE_MINOR_AXIS_MARKER: i32 = -5;
const TEXT_BASELINE_MARKER: i32 = -6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionalAxis {
    TextBaseline,
    EllipseMajor,
    EllipseMinor,
}

impl ParametricRef {
    pub fn whole(entity: Handle) -> Self {
        Self {
            entity,
            marker: None,
        }
    }

    pub fn point(entity: Handle, marker: i32) -> Self {
        Self {
            entity,
            marker: Some(marker),
        }
    }

    /// The circle/arc-center special case (`marker == -3`), broken out as
    /// its own constructor since `-3` alone reads as a magic number
    /// everywhere it would otherwise appear.
    pub fn center(entity: Handle) -> Self {
        Self {
            entity,
            marker: Some(-3),
        }
    }

    /// Select one straight segment of a polyline.
    pub fn segment(entity: Handle, index: usize) -> Self {
        Self {
            entity,
            marker: Some(POLYLINE_SEGMENT_MARKER_BASE - index as i32),
        }
    }

    pub fn segment_index(self) -> Option<usize> {
        let marker = self.marker?;
        (marker <= POLYLINE_SEGMENT_MARKER_BASE && marker > POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE)
            .then(|| (POLYLINE_SEGMENT_MARKER_BASE - marker) as usize)
    }

    /// Select the midpoint of one straight polyline segment.
    pub fn segment_midpoint(entity: Handle, index: usize) -> Self {
        Self {
            entity,
            marker: Some(POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE - index as i32),
        }
    }

    pub fn segment_midpoint_index(self) -> Option<usize> {
        let marker = self.marker?;
        (marker <= POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE
            && marker > POLYLINE_SEGMENT_CENTER_MARKER_BASE)
            .then(|| (POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE - marker) as usize)
    }

    /// Select the center of one curved polyline segment.
    pub fn segment_center(entity: Handle, index: usize) -> Self {
        Self {
            entity,
            marker: Some(POLYLINE_SEGMENT_CENTER_MARKER_BASE - index as i32),
        }
    }

    pub fn segment_center_index(self) -> Option<usize> {
        let marker = self.marker?;
        (marker <= POLYLINE_SEGMENT_CENTER_MARKER_BASE)
            .then(|| (POLYLINE_SEGMENT_CENTER_MARKER_BASE - marker) as usize)
    }

    /// Select the displayed baseline of a Text or MText entity.
    pub fn text_baseline(entity: Handle) -> Self {
        Self {
            entity,
            marker: Some(TEXT_BASELINE_MARKER),
        }
    }

    /// Select the major axis of an ellipse or elliptical arc.
    pub fn ellipse_major_axis(entity: Handle) -> Self {
        Self {
            entity,
            marker: Some(ELLIPSE_MAJOR_AXIS_MARKER),
        }
    }

    /// Select the minor axis of an ellipse or elliptical arc.
    pub fn ellipse_minor_axis(entity: Handle) -> Self {
        Self {
            entity,
            marker: Some(ELLIPSE_MINOR_AXIS_MARKER),
        }
    }

    pub fn directional_axis(self) -> Option<DirectionalAxis> {
        match self.marker? {
            TEXT_BASELINE_MARKER => Some(DirectionalAxis::TextBaseline),
            ELLIPSE_MAJOR_AXIS_MARKER => Some(DirectionalAxis::EllipseMajor),
            ELLIPSE_MINOR_AXIS_MARKER => Some(DirectionalAxis::EllipseMinor),
            _ => None,
        }
    }
}

/// The finite guide used to pick, display and serialize a directional text or
/// ellipse reference. Constraint equations treat the guide as an infinite
/// line; its finite length only makes selection and native persistence stable.
pub fn directional_axis_endpoints(
    entity: &document::EntityType,
    reference: ParametricRef,
) -> Option<[Vector3; 2]> {
    match (entity, reference.directional_axis()?) {
        (document::EntityType::Text(text), DirectionalAxis::TextBaseline) => {
            use document::entities::TextHorizontalAlignment as Alignment;

            if matches!(
                text.horizontal_alignment,
                Alignment::Aligned | Alignment::Fit
            ) {
                if let Some(end) = text
                    .alignment_point
                    .filter(|end| (*end - text.insertion_point).length_squared() > 1.0e-18)
                {
                    return Some([text.insertion_point, end]);
                }
            }
            let length = text.height.abs().max(1.0);
            Some([
                text.insertion_point,
                text.insertion_point
                    + Vector3::new(text.rotation.cos(), text.rotation.sin(), 0.0) * length,
            ])
        }
        (document::EntityType::MText(text), DirectionalAxis::TextBaseline) => {
            let length = text.height.abs().max(1.0);
            Some([
                text.insertion_point,
                text.insertion_point
                    + Vector3::new(text.rotation.cos(), text.rotation.sin(), 0.0) * length,
            ])
        }
        (document::EntityType::Ellipse(ellipse), axis) => {
            let major_length = ellipse.major_axis.length();
            if major_length <= 1.0e-12 {
                return None;
            }
            let vector = match axis {
                DirectionalAxis::EllipseMajor => ellipse.major_axis,
                DirectionalAxis::EllipseMinor => {
                    let major = ellipse.major_axis / major_length;
                    let normal = ellipse.normal.normalize();
                    Vector3::new(
                        normal.y * major.z - normal.z * major.y,
                        normal.z * major.x - normal.x * major.z,
                        normal.x * major.y - normal.y * major.x,
                    ) * (major_length * ellipse.minor_axis_ratio)
                }
                DirectionalAxis::TextBaseline => return None,
            };
            (vector.length_squared() > 1.0e-24).then_some([ellipse.center, ellipse.center + vector])
        }
        _ => None,
    }
}

/// The axis a lone Horizontal/Vertical reference — or two points on one
/// entity — turns onto its datum: the entity, the anchor that stays, the
/// axis end that moves, and for a polyline the vertex to move instead of
/// turning the whole entity.
pub fn axis_alignment_target(
    document: &document::Document,
    refs: &[ParametricRef],
) -> Option<(Handle, Vector3, Vector3, Option<usize>)> {
    let (handle, start_marker, end_marker) = match refs {
        [reference] => {
            let entity = document.get_entity(reference.entity)?;
            if reference.directional_axis().is_some() {
                let [start, end] = directional_axis_endpoints(entity, *reference)?;
                return Some((reference.entity, start, end, None));
            }
            let index = reference.segment_index().map_or(0, |index| index as i32);
            (reference.entity, index, index + 1)
        }
        [first, second] if first.entity == second.entity => {
            (first.entity, first.marker?, second.marker?)
        }
        _ => return None,
    };
    let entity = document.get_entity(handle)?;
    let start = resolve_point(entity, start_marker)?;
    let end = resolve_point(entity, end_marker)?;
    let vertex = matches!(
        entity,
        document::EntityType::LwPolyline(_) | document::EntityType::Polyline2D(_)
    )
    .then(|| usize::try_from(end_marker).ok())
    .flatten();
    Some((handle, start, end, vertex))
}

/// Moves one polyline vertex in its plane; `false` for any other entity.
pub fn set_polyline_vertex(
    entity: &mut document::EntityType,
    index: usize,
    x: f64,
    y: f64,
) -> bool {
    let Some(index) = polyline_vertex_index(entity, index) else {
        return false;
    };
    match entity {
        document::EntityType::LwPolyline(polyline) => polyline
            .vertices
            .get_mut(index)
            .map(|vertex| {
                vertex.location.x = x;
                vertex.location.y = y;
            })
            .is_some(),
        document::EntityType::Polyline2D(polyline) => polyline
            .vertices
            .get_mut(index)
            .map(|vertex| {
                vertex.location.x = x;
                vertex.location.y = y;
            })
            .is_some(),
        _ => false,
    }
}

/// The size an Equal relation copies.
#[derive(Clone, Copy)]
pub enum EqualSize {
    /// A line's or a straight polyline segment's length.
    Length(f64),
    /// A circle's or an arc's radius.
    Radius(f64),
}

pub fn equal_size(
    document: &document::Document,
    reference: ParametricRef,
) -> Option<EqualSize> {
    let entity = document.get_entity(reference.entity)?;
    match entity {
        document::EntityType::Circle(circle) if reference.marker.is_none() => {
            Some(EqualSize::Radius(circle.radius))
        }
        document::EntityType::Arc(arc) if reference.marker.is_none() => {
            Some(EqualSize::Radius(arc.radius))
        }
        document::EntityType::Line(_)
        | document::EntityType::LwPolyline(_)
        | document::EntityType::Polyline2D(_) => {
            let index = reference.segment_index().map_or(0, |index| index as i32);
            let start = resolve_point(entity, index)?;
            let end = resolve_point(entity, index + 1)?;
            let length = (end - start).length();
            (length > 1.0e-12).then_some(EqualSize::Length(length))
        }
        _ => None,
    }
}

/// `follower` resized to `first`'s size the way the reference does it: a
/// line or segment keeps its start and direction and only its end moves,
/// a circle or arc keeps its center and takes the radius. `None` when the
/// two do not share a size kind.
pub fn equal_size_follower(
    document: &document::Document,
    first: ParametricRef,
    follower: ParametricRef,
) -> Option<document::EntityType> {
    let size = equal_size(document, first)?;
    let original = document.get_entity(follower.entity)?;
    let mut entity = original.clone();
    match size {
        EqualSize::Radius(radius) if follower.marker.is_none() => match &mut entity {
            document::EntityType::Circle(circle) => circle.radius = radius,
            document::EntityType::Arc(arc) => arc.radius = radius,
            _ => return None,
        },
        EqualSize::Length(length) => {
            let index = follower.segment_index().map_or(0, |index| index as i32);
            let start = resolve_point(original, index)?;
            let end = resolve_point(original, index + 1)?;
            let current = (end - start).length();
            if current <= 1.0e-12 {
                return None;
            }
            let scale = length / current;
            let x = start.x + (end.x - start.x) * scale;
            let y = start.y + (end.y - start.y) * scale;
            if matches!(
                original,
                document::EntityType::LwPolyline(_) | document::EntityType::Polyline2D(_)
            ) {
                if !set_polyline_vertex(&mut entity, index as usize + 1, x, y) {
                    return None;
                }
            } else if let (document::EntityType::Line(line), None) = (&mut entity, follower.marker)
            {
                line.end.x = x;
                line.end.y = y;
            } else {
                return None;
            }
        }
        _ => return None,
    }
    Some(entity)
}

/// The first free `d1`, `d2`, … name a new dimensional constraint takes.
pub fn next_dimensional_parameter_name(
    table: &crate::named_parameters::ParameterTable,
) -> String {
    (1..)
        .map(|n| format!("d{n}"))
        .find(|name| !table.contains(name))
        .unwrap_or_else(|| "d1".to_string())
}

/// The first free `rad1`/`dia1`, `rad2`/`dia2`, … name a new radius or
/// diameter constraint takes.
pub fn next_radial_parameter_name(
    table: &crate::named_parameters::ParameterTable,
    diameter: bool,
) -> String {
    let prefix = if diameter { "dia" } else { "rad" };
    (1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|name| !table.contains(name))
        .unwrap_or_else(|| format!("{prefix}1"))
}

/// The first free `ang1`, `ang2`, … name a new angular constraint takes.
pub fn next_angular_parameter_name(
    table: &crate::named_parameters::ParameterTable,
) -> String {
    (1..)
        .map(|n| format!("ang{n}"))
        .find(|name| !table.contains(name))
        .unwrap_or_else(|| "ang1".to_string())
}

/// An angle as the reference displays it: a negative or over-full value is
/// brought into one turn (`-30` → `330`, `400` → `40`), a full turn stays.
pub fn normalize_angle_display(degrees: f64) -> f64 {
    if !degrees.is_finite() || (degrees.abs() - 360.0).abs() < 1.0e-9 {
        degrees
    } else {
        degrees.rem_euclid(360.0)
    }
}

/// The angular precision (DIMADEC, or DIMDEC when unset) of a dimension
/// style, by name or the drawing's current one.
pub fn angle_decimals(document: &document::Document, style_name: Option<&str>) -> usize {
    let requested = style_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| document.header.current_dimstyle_name.trim());
    let style = document
        .dim_styles
        .iter()
        .find(|style| style.name.eq_ignore_ascii_case(requested))
        .or_else(|| {
            document
                .dim_styles
                .iter()
                .find(|style| style.name.eq_ignore_ascii_case("Standard"))
        });
    style
        .map(|style| {
            if style.dimadec < 0 {
                style.dimdec
            } else {
                style.dimadec
            }
        })
        .unwrap_or(0)
        .clamp(0, 8) as usize
}

/// The constraint-bar label that draws a dynamic dimension's lock mark.
pub const DYNAMIC_DIMENSION_GLYPH: &str = "\u{1F512}";

/// The on-screen text height of a dynamic dimension, in pixels.
pub const DYNAMIC_DIMENSION_TEXT_PX: f32 = 12.0;

/// A dimensional constraint's length in the drawing's LUNITS and LUPREC, with
/// the trailing zeros dropped: `100`, `111.8034`, `5'-9"`.
pub fn constraint_length_text(value: f64) -> String {
    use crate::entities::common::{format_length, without_trailing_zeros};
    without_trailing_zeros(|| format_length(value))
}

/// A dimensional constraint's angle, given in degrees, within one turn and in
/// the drawing's AUNITS. Decimal degrees take `decimals`, the precision of the
/// dimension (DIMADEC); the other formats take AUPREC.
pub fn constraint_angle_text(degrees: f64, decimals: usize) -> String {
    use crate::entities::common::{format_angle, unit_context};
    let degrees = normalize_angle_display(degrees);
    if unit_context().aunits == 0 {
        format!("{degrees:.decimals$}")
    } else {
        format_angle(degrees.to_radians())
    }
}

/// The text a dynamic dimension shows: CONSTRAINTNAMEFORMAT 0 = name,
/// 1 = value, 2 = name=value, the value in the drawing's units with its
/// trailing zeros dropped (`d9=80`, `d1=111.8034`). A parameter defined by a
/// formula shows the formula behind `fx:` (`fx: len=d1*2`); a reference
/// (driven) constraint's text sits in parentheses; an annotational one prints
/// every decimal place.
pub fn dynamic_dimension_text(
    name: &str,
    value: f64,
    format: u8,
    reference: bool,
    expression: Option<&str>,
    annotational: bool,
    angle_decimals: Option<usize>,
) -> String {
    let formula = expression
        .map(str::trim)
        .filter(|source| !source.is_empty() && source.parse::<f64>().is_err());
    let shown = match (formula, angle_decimals) {
        (Some(source), _) => source.to_string(),
        // An angle shows at angular precision, within one turn (`ang1=27`).
        (None, Some(decimals)) => constraint_angle_text(value, decimals),
        // An annotational dimension keeps every place (`d1=100.0000`).
        (None, None) if annotational => crate::entities::prompt_values::length(value),
        (None, None) => constraint_length_text(value),
    };
    let text = match format {
        0 => name.to_string(),
        1 => shown,
        _ => format!("{name}={shown}"),
    };
    let text = if formula.is_some() {
        format!("fx: {text}")
    } else {
        text
    };
    if reference {
        format!("({text})")
    } else {
        text
    }
}

/// The expression a measured value seeds a parameter with: twelve
/// significant digits with the trailing zeros dropped (`100`,
/// `111.803398875`), as the reference stores it.
pub fn measured_expression(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    // Solver noise (24.9999999047) reads as the round value it means.
    let snapped = (value * 1.0e4).round() / 1.0e4;
    let value = if (value - snapped).abs() < 1.0e-6 {
        snapped
    } else {
        value
    };
    let magnitude = value.abs();
    let integer_digits = if magnitude < 1.0 {
        1
    } else {
        magnitude.log10().floor() as i32 + 1
    };
    let decimals = (12 - integer_digits).clamp(0, 12) as usize;
    let text = format!("{value:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text.as_str()
    };
    if text.is_empty() || text == "-" || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// Writes a constraint point's position: a line's start (0) or end (1), a
/// polyline's vertex by index. Other entities and markers are left alone.
///
/// The inverse of [`resolve_point`], which reads polyline vertices in WCS
/// through the polyline's OCS: the world point goes back into the OCS the
/// vertex is stored in (a mirrored polyline has a -Z normal, and writing the
/// world X into its OCS X would flip the vertex), the elevation stays the
/// polyline's own, and the closing segment's end marker names vertex 0.
pub fn set_resolved_point(
    entity: &mut document::EntityType,
    marker: i32,
    point: Vector3,
) -> bool {
    if marker < 0 {
        return false;
    }
    let index = polyline_vertex_index(entity, marker as usize).unwrap_or(marker as usize);
    let to_ocs = |normal: Vector3| {
        crate::entities::transform::wcs_point_to_ocs(
            (point.x, point.y, point.z),
            (normal.x, normal.y, normal.z),
        )
    };
    match entity {
        document::EntityType::Line(line) => match marker {
            0 => line.start = point,
            1 => line.end = point,
            _ => return false,
        },
        document::EntityType::LwPolyline(polyline) => {
            let (x, y, _) = to_ocs(polyline.normal);
            let Some(vertex) = polyline.vertices.get_mut(index) else {
                return false;
            };
            vertex.location = document::types::Vector2::new(x, y);
        }
        document::EntityType::Polyline2D(polyline) => {
            let (x, y, _) = to_ocs(polyline.normal);
            let Some(vertex) = polyline.vertices.get_mut(index) else {
                return false;
            };
            vertex.location.x = x;
            vertex.location.y = y;
        }
        _ => return false,
    }
    true
}

/// Where the reference puts the second line of an Aligned 2Lines pick: it
/// turns about its start to run with the first line (keeping its heading
/// and length) and settles at the distance the first line's picked point
/// had from its original line, on the side nearer to where the turn left
/// it — the right-hand side of the first line when both are as near.
pub fn two_lines_placement(
    first_ends: [glam::DVec3; 2],
    first_pick: glam::DVec3,
    second_ends: [glam::DVec3; 2],
) -> Option<[glam::DVec3; 2]> {
    let [f0, f1] = first_ends;
    let [s0, s1] = second_ends;
    let f_dir = (f1 - f0).try_normalize()?;
    let normal = glam::DVec3::new(-f_dir.y, f_dir.x, 0.0);
    let s_dir = (s1 - s0).try_normalize()?;
    let length = (s1 - s0).length();
    let pick = f0 + f_dir * (first_pick - f0).dot(f_dir);
    let offset = pick - s0;
    let distance = (s_dir.x * offset.y - s_dir.y * offset.x).abs();
    let heading = if s_dir.dot(f_dir) >= 0.0 {
        f_dir
    } else {
        -f_dir
    };
    let turned = (s0 - f0).dot(normal);
    let target = if turned.abs() <= 1.0e-9 {
        -distance
    } else if (turned - distance).abs() <= (turned + distance).abs() {
        distance
    } else {
        -distance
    };
    let shift = normal * (target - turned);
    Some([s0 + shift, s0 + heading * length + shift])
}

/// The second line of an Aligned 2Lines pick moved to where
/// [`two_lines_placement`] puts it, or `None` when either line cannot be
/// resolved or written back.
///
/// Out of line and boxed on purpose: the caller is an arm of the command
/// driver's result dispatcher, whose debug-build frame is on the stack of
/// every click, and an `EntityType` held there is paid for on each of them.
#[inline(never)]
pub fn two_lines_placed_entity(
    document: &document::Document,
    first_ends: [ParametricRef; 2],
    first_pick: glam::DVec3,
    second_line: ParametricRef,
    second_ends: [ParametricRef; 2],
) -> Option<Box<document::EntityType>> {
    let world = |reference: ParametricRef| {
        let point = resolve_point(document.get_entity(reference.entity)?, reference.marker?)?;
        Some(glam::DVec3::new(point.x, point.y, point.z))
    };
    let ends = |pair: [ParametricRef; 2]| Some([world(pair[0])?, world(pair[1])?]);
    let points = two_lines_placement(ends(first_ends)?, first_pick, ends(second_ends)?)?;
    let mut entity = Box::new(document.get_entity(second_line.entity)?.clone());
    let written = second_ends.iter().zip(points).all(|(reference, point)| {
        reference.marker.is_some_and(|marker| {
            set_resolved_point(&mut entity, marker, Vector3::new(point.x, point.y, point.z))
        })
    });
    written.then_some(entity)
}

/// Moves a dynamic dimension's extension origins to `first`/`second`,
/// keeping its dimension line where it was; true when anything moved.
pub fn dynamic_dimension_follow_points(
    dimension: &mut document::entities::Dimension,
    first: Vector3,
    second: Vector3,
) -> bool {
    use document::entities::Dimension;
    let same = |a: Vector3, b: Vector3| (a - b).length_squared() < 1.0e-16;
    let to_dvec = |p: Vector3| glam::DVec3::new(p.x, p.y, p.z);
    let (current_first, current_second, definition, axis) = match dimension {
        Dimension::Aligned(d) => (d.first_point, d.second_point, d.definition_point, None),
        Dimension::Linear(d) => (
            d.first_point,
            d.second_point,
            d.definition_point,
            Some(glam::DVec3::new(d.rotation.cos(), d.rotation.sin(), 0.0)),
        ),
        _ => return false,
    };
    if same(current_first, first) && same(current_second, second) {
        return false;
    }
    // The dimension line keeps its distance from the geometry it measures,
    // so it travels with the profile instead of staying where it was.
    let up = glam::DVec3::Z;
    let definition = to_dvec(definition);
    let definition = match axis {
        None => {
            let normal =
                |a: Vector3, b: Vector3| up.cross(to_dvec(b) - to_dvec(a)).normalize_or_zero();
            let offset =
                (definition - to_dvec(current_first)).dot(normal(current_first, current_second));
            to_dvec(first) + normal(first, second) * offset
        }
        Some(axis) => {
            let normal = up.cross(axis).normalize_or_zero();
            let moved = (to_dvec(first) - to_dvec(current_first) + to_dvec(second)
                - to_dvec(current_second))
                * 0.5;
            definition + normal * moved.dot(normal)
        }
    };
    let text = dimension.base().user_text.clone();
    let rebuilt = match axis {
        None => crate::entities::dimension::build::aligned::aligned_dimension_entity(
            to_dvec(first),
            to_dvec(second),
            definition,
            text,
        ),
        Some(axis) => crate::entities::dimension::build::linear::linear_dimension_entity(
            to_dvec(first),
            to_dvec(second),
            definition,
            axis,
            text,
        ),
    };
    let document::EntityType::Dimension(mut rebuilt) = rebuilt else {
        return false;
    };
    // Everything but the geometry stays: identity, layer, color, style, xdata.
    let base = dimension.base();
    let target = rebuilt.base_mut();
    target.common = base.common.clone();
    target.style_name = base.style_name.clone();
    target.text_rotation = base.text_rotation;
    target.attachment_point = base.attachment_point;
    target.line_spacing_style = base.line_spacing_style;
    target.line_spacing_factor = base.line_spacing_factor;
    *dimension = *rebuilt;
    true
}

/// The end points of a line reference: a line's two ends, or the picked
/// polyline segment's vertices.
pub fn line_ends(
    entity: &document::EntityType,
    reference: ParametricRef,
) -> Option<(Vector3, Vector3)> {
    let (start, end) = match reference.segment_index() {
        Some(index) => {
            let index = index as i32;
            let end = resolve_point(entity, index + 1).map_or(0, |_| index + 1);
            (index, end)
        }
        None => (0, 1),
    };
    resolve_point(entity, start).zip(resolve_point(entity, end))
}

/// Where an angular constraint's sides are now: both lines' ends for a
/// two-line angle, `[vertex, first, second]` for a three-point one.
pub fn angular_follow_points(
    document: &document::Document,
    constraint: &ParametricConstraint,
) -> Option<Vec<Vector3>> {
    match (constraint.kind, constraint.refs.as_slice()) {
        (ConstraintKind::Angle, [first, second]) => {
            let (a, b) = line_ends(document.get_entity(first.entity)?, *first)?;
            let (c, d) = line_ends(document.get_entity(second.entity)?, *second)?;
            Some(vec![a, b, c, d])
        }
        (ConstraintKind::Angle3Point, [first, vertex, second]) => {
            let world = |reference: &ParametricRef| {
                resolve_point(document.get_entity(reference.entity)?, reference.marker?)
            };
            Some(vec![world(vertex)?, world(first)?, world(second)?])
        }
        _ => None,
    }
}

/// A radial constraint's circle or arc: its centre and radius now.
pub fn radial_geometry(
    document: &document::Document,
    constraint: &ParametricConstraint,
) -> Option<(glam::DVec3, f64)> {
    let reference = constraint.refs.first()?;
    let (center, radius) = match document.get_entity(reference.entity)? {
        document::EntityType::Circle(circle) => (circle.center, circle.radius),
        document::EntityType::Arc(arc) => (arc.center, arc.radius),
        _ => return None,
    };
    Some((glam::DVec3::new(center.x, center.y, center.z), radius))
}

/// Rebuilds a dynamic radial dimension on its circle's current centre and
/// radius, keeping the direction its dimension line was placed in; true
/// when anything moved.
pub fn dynamic_dimension_follow_radial(
    dimension: &mut document::entities::Dimension,
    center: glam::DVec3,
    radius: f64,
) -> bool {
    use document::entities::Dimension;
    let to_dvec = |p: Vector3| glam::DVec3::new(p.x, p.y, p.z);
    let same = |a: Vector3, b: Vector3| (a - b).length_squared() < 1.0e-16;
    let text = dimension.base().user_text.clone();
    let (rebuilt, leader) = match &*dimension {
        Dimension::Radius(d) => {
            let direction = to_dvec(d.definition_point) - to_dvec(d.angle_vertex);
            let direction = direction.try_normalize().unwrap_or(glam::DVec3::X);
            (
                crate::entities::dimension::build::radial::radius_constraint_entity(
                    center,
                    radius,
                    center + direction * radius.max(1.0e-9),
                    text,
                ),
                d.leader_length,
            )
        }
        Dimension::Diameter(d) => {
            let direction = to_dvec(d.angle_vertex) - to_dvec(d.definition_point);
            let direction = direction.try_normalize().unwrap_or(glam::DVec3::X);
            (
                crate::entities::dimension::build::radial::diameter_constraint_entity(
                    center,
                    radius,
                    center + direction * radius.max(1.0e-9),
                    text,
                ),
                d.leader_length,
            )
        }
        _ => return false,
    };
    let Some(document::EntityType::Dimension(mut rebuilt)) = rebuilt else {
        return false;
    };
    let unchanged = match (&*dimension, &*rebuilt) {
        (Dimension::Radius(old), Dimension::Radius(new)) => {
            same(old.angle_vertex, new.angle_vertex)
                && same(old.definition_point, new.definition_point)
        }
        (Dimension::Diameter(old), Dimension::Diameter(new)) => {
            same(old.angle_vertex, new.angle_vertex)
                && same(old.definition_point, new.definition_point)
        }
        _ => false,
    };
    if unchanged {
        return false;
    }
    match &mut *rebuilt {
        Dimension::Radius(new) => new.leader_length = leader,
        Dimension::Diameter(new) => new.leader_length = leader,
        _ => {}
    }
    let base = dimension.base();
    let target = rebuilt.base_mut();
    target.common = base.common.clone();
    target.style_name = base.style_name.clone();
    target.text_rotation = base.text_rotation;
    target.attachment_point = base.attachment_point;
    target.line_spacing_style = base.line_spacing_style;
    target.line_spacing_factor = base.line_spacing_factor;
    *dimension = *rebuilt;
    true
}

/// Rebuilds a dynamic angular dimension on its sides' current positions,
/// keeping its arc point; true when anything moved.
pub fn dynamic_dimension_follow_angle(
    dimension: &mut document::entities::Dimension,
    points: &[Vector3],
) -> bool {
    use document::entities::Dimension;
    let same = |a: Vector3, b: Vector3| (a - b).length_squared() < 1.0e-16;
    let to_dvec = |p: Vector3| glam::DVec3::new(p.x, p.y, p.z);
    let text = dimension.base().user_text.clone();
    let rebuilt = match (&*dimension, points) {
        (Dimension::Angular2Ln(d), [a, b, c, e]) => {
            if same(d.first_point, *a)
                && same(d.second_point, *b)
                && same(d.angle_vertex, *c)
                && same(d.definition_point, *e)
            {
                return false;
            }
            crate::entities::dimension::build::angular::angular_two_line_entity(
                to_dvec(*a),
                to_dvec(*b),
                to_dvec(*c),
                to_dvec(*e),
                to_dvec(d.dimension_arc),
                text,
            )
        }
        (Dimension::Angular3Pt(d), [vertex, first, second]) => {
            if same(d.angle_vertex, *vertex)
                && same(d.first_point, *first)
                && same(d.second_point, *second)
            {
                return false;
            }
            crate::entities::dimension::build::angular::angular_three_point_entity(
                to_dvec(*vertex),
                to_dvec(*first),
                to_dvec(*second),
                to_dvec(d.definition_point),
                text,
            )
        }
        _ => return false,
    };
    let Some(document::EntityType::Dimension(mut rebuilt)) = rebuilt else {
        return false;
    };
    let base = dimension.base();
    let target = rebuilt.base_mut();
    target.common = base.common.clone();
    target.style_name = base.style_name.clone();
    target.text_rotation = base.text_rotation;
    target.attachment_point = base.attachment_point;
    target.line_spacing_style = base.line_spacing_style;
    target.line_spacing_factor = base.line_spacing_factor;
    *dimension = *rebuilt;
    true
}

/// What stays put when a dimensional constraint's value changes: its first
/// point, and — when the distance runs perpendicular to a line that owns
/// that point (2Lines, line-first Point & line) — the whole line, so the
/// other object moves, as in the reference. An angle keeps its first side
/// (a two-line angle) or its vertex and first point (a three-point one).
pub fn dimensional_anchor_refs(
    document: &document::Document,
    refs: &[ParametricRef],
) -> Vec<ParametricRef> {
    let Some(&first) = refs.first() else {
        return Vec::new();
    };
    // A whole circle or arc (a radius or diameter): its centre stays and the
    // value resizes it. This is what a parameter edit through -PARAMETERS or
    // Properties goes through; the command itself passes the anchor directly.
    if refs.len() == 1
        && first.marker.is_none()
        && matches!(
            document.get_entity(first.entity),
            Some(document::EntityType::Circle(_) | document::EntityType::Arc(_))
        )
    {
        return vec![ParametricRef::center(first.entity)];
    }
    // Three point references: a three-point angle `[first, vertex, second]`.
    if refs.len() == 3
        && refs
            .iter()
            .all(|reference| reference.marker.is_some() && reference.segment_index().is_none())
    {
        return vec![refs[1], first];
    }
    // A two-line angle whose first side is a polyline segment: pin its ends.
    if refs.len() == 2 && first.marker.is_none() {
        return vec![first];
    }
    if let (2, Some(index)) = (refs.len(), first.segment_index()) {
        let index = index as i32;
        let end = document
            .get_entity(first.entity)
            .and_then(|entity| resolve_point(entity, index + 1))
            .map_or(0, |_| index + 1);
        return vec![
            ParametricRef::point(first.entity, index),
            ParametricRef::point(first.entity, end),
        ];
    }
    let mut anchors = vec![first];
    if let Some(&line) = refs.get(2).filter(|line| line.entity == first.entity) {
        let ends = match line.segment_index() {
            Some(index) => {
                let index = index as i32;
                let end = document
                    .get_entity(line.entity)
                    .and_then(|entity| resolve_point(entity, index + 1))
                    .map_or(0, |_| index + 1);
                [
                    ParametricRef::point(line.entity, index),
                    ParametricRef::point(line.entity, end),
                ]
            }
            None => [
                ParametricRef::point(line.entity, 0),
                ParametricRef::point(line.entity, 1),
            ],
        };
        anchors.extend(ends.into_iter().filter(|end| *end != first));
    }
    anchors
}

/// The constraint a dynamic dimension shows, with the table its parameter
/// lives in.
pub fn dynamic_dimension_constraint(
    sets: &[ParametricConstraintSet],
    handle: Handle,
) -> Option<(&ParametricConstraintSet, &ParametricConstraint)> {
    sets.iter().find_map(|set| {
        let id = set
            .dimensions
            .iter()
            .find_map(|(id, dimension)| (*dimension == handle).then_some(*id))?;
        Some((set, set.get(id)?))
    })
}

/// Grabbed points are exact kernel inputs; the solver anchors the remaining
/// endpoint coordinates according to the line's directional constraints.
pub fn grip_solve_anchor_refs(
    entity: &document::EntityType,
    handle: Handle,
    grip_id: usize,
) -> Vec<ParametricRef> {
    match entity {
        document::EntityType::Line(_) if grip_id <= 1 => {
            vec![ParametricRef::point(handle, grip_id as i32)]
        }
        document::EntityType::LwPolyline(polyline) if grip_id < polyline.vertices.len() => {
            vec![ParametricRef::point(handle, grip_id as i32)]
        }
        document::EntityType::LwPolyline(polyline) => {
            let segment = grip_id - polyline.vertices.len();
            if polyline
                .vertices
                .get(segment)
                .is_some_and(|vertex| vertex.bulge.abs() < 1e-9)
                && (segment + 1 < polyline.vertices.len() || polyline.is_closed)
            {
                vec![ParametricRef::segment(handle, segment)]
            } else {
                Vec::new()
            }
        }
        document::EntityType::Polyline2D(polyline) if grip_id < polyline.vertices.len() => {
            vec![ParametricRef::point(handle, grip_id as i32)]
        }
        document::EntityType::Arc(_) => match grip_id {
            0 => vec![ParametricRef::center(handle)],
            1..=3 => vec![ParametricRef::whole(handle)],
            _ => Vec::new(),
        },
        document::EntityType::Circle(_) => match grip_id {
            0 => vec![ParametricRef::center(handle)],
            1..=4 => vec![ParametricRef::whole(handle)],
            _ => Vec::new(),
        },
        document::EntityType::Ellipse(_) => match grip_id {
            0 => vec![ParametricRef::center(handle)],
            1..=6 => vec![ParametricRef::whole(handle)],
            _ => Vec::new(),
        },
        document::EntityType::Point(_)
        | document::EntityType::Insert(_)
        | document::EntityType::Text(_)
        | document::EntityType::MText(_)
            if grip_id == 0 =>
        {
            vec![ParametricRef::point(handle, 0)]
        }
        _ => Vec::new(),
    }
}

/// The friendly, user-facing constraint types — the "what button did they
/// click" vocabulary, one layer above the `opencadkernel_constraints` primitives each maps
/// onto (that mapping is `constraint_map`, a later stage; see the design
/// doc §2). Named and grouped the same way the existing one-shot ribbon
/// tools are (`crate::modules::parametric::tools`), plus the
/// endpoint-picking kinds (`Coincident`, `Radius`, `Tangent`) that one-shot
/// group never needed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConstraintKind {
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    Equal,
    /// Distance between two points, or a single line's length, or a
    /// circle/arc's diameter — which reading applies depends on `refs`'
    /// shape, mirroring how `DistanceConstraintCommand`
    /// (`src/modules/draw/constrain/value.rs`) already infers it from the
    /// selected entity.
    Distance,
    Angle,
    /// Angle defined by two rays sharing the middle point.
    Angle3Point,
    Radius,
    Tangent,
    /// An open spline endpoint remains curvature-continuous with another bounded curve endpoint.
    Smooth,
    /// Two circles/arcs share a center — `refs`: `[center(a), center(b)]`.
    /// Solves identically to `Coincident` (`parametric_solve.rs` broadens that
    /// match arm rather than duplicating it) — only the DWG-native class
    /// name (`ACCONCENTRICCONSTRAINT` vs `ACPOINTCOINCIDENCECONSTRAINT`)
    /// and the UI entry point differ.
    Concentric,
    /// A point sits at a circle/arc's center — `refs`: `[point, center(circle)]`.
    /// Same solver math as `Coincident`/`Concentric`, different DWG class
    /// name (`ACCENTERPOINTCONSTRAINT`).
    CenterPoint,
    /// Two lines share the same infinite line — `refs`: `[whole(a), whole(b)]`.
    Colinear,
    /// A point sits at another line's midpoint — `refs`: `[point, whole(line)]`.
    Midpoint,
    /// Locks a whole entity at its current position — `refs`: `[whole(entity)]`.
    /// No `driving_param`: the target is the entity's own live geometry at
    /// solve time, not a typed value (see `parametric_solve.rs`'s `Fixed` arm).
    Fixed,
    /// A point lies anywhere along a line's or circle's curve (not
    /// restricted to an endpoint/center) — `refs`: `[point, whole(entity)]`.
    PointOnCurve,
    /// The distance between one point pair equals the distance between
    /// another — `refs`: `[p1, p2, p3, p4]` (`dist(p1,p2) == dist(p3,p4)`).
    /// For the supported entity types, equal curvature is already covered
    /// by the circle/circle radius branch of `Equal`.
    EqualDistance,
    /// Two points or compatible curves are symmetric across a line.
    /// Point mode stores two point refs plus the axis. Object mode stores two
    /// whole/segment refs plus the axis and constrains the complete relevant
    /// geometry: line direction, circular center/radius, or ellipse
    /// center/axes.
    Symmetric,
    /// A circle/arc's diameter (twice `Radius`'s target) — `refs`:
    /// `[whole(circle_or_arc)]`. Same DWG class as `Radius`
    /// (`ACRADIUSDIAMETERCONSTRAINT`), distinguished only by the
    /// `RadiusDiameterConstrType` mode byte
    /// (`dwg_native_constraints.rs`), rather than a distinct object type.
    Diameter,
    /// The X-only (resp. Y-only) component of the distance between two
    /// points — `refs`: `[p1, p2]`, same shape as `Distance`. Same DWG
    /// class as `Distance` (`ACDISTANCECONSTRAINT`) with its
    /// `DirectionType` set to a fixed `(1,0,0)`/`(0,1,0)` direction.
    DistanceX,
    DistanceY,
    /// Signed point-to-point distance along an arbitrary fixed direction,
    /// or along a direction derived from a third line reference.
    DistanceDirected,
    /// A line perpendicular to a circle/arc's tangent at their point of
    /// contact — `refs`: `[whole(a), whole(b)]`, either order. For the
    /// Line/Circle-only entity model this is equivalent to "the line
    /// passes through the circle's center" (a circle's radius is always
    /// normal to its own tangent), so it solves via the same `PointOnLine`
    /// primitive `PointOnCurve` already uses. Distinct from
    /// `Perpendicular` (line-to-line only). Line-Line has no meaning here
    /// (that's plain `Perpendicular`) and isn't buildable.
    Normal,
    /// A standard rigid geometry container. Its referenced points keep their
    /// original relative distances while the whole set may translate or rotate.
    RigidSet,
}

pub use crate::entities::object::ConstraintId;

pub mod distance_direction_type {
    pub const UNDIRECTED: u8 = 0;
    pub const FIXED: u8 = 1;
    pub const PARALLEL_TO_LINE: u8 = 2;
    pub const PERPENDICULAR_TO_LINE: u8 = 3;
}

pub mod angle_sector {
    pub const PARALLEL_COUNTERCLOCKWISE: u8 = 0;
    pub const ANTIPARALLEL_CLOCKWISE: u8 = 1;
    pub const PARALLEL_CLOCKWISE: u8 = 2;
    pub const ANTIPARALLEL_COUNTERCLOCKWISE: u8 = 3;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeConstraintOrigin {
    pub group: Handle,
    pub node: i32,
}

/// One runtime constraint: a friendly [`ConstraintKind`], the
/// entities/points it relates, and — for a dimensional kind — the value
/// driving it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParametricConstraint {
    pub id: ConstraintId,
    pub kind: ConstraintKind,
    pub refs: Vec<ParametricRef>,
    /// The target for a dimensional constraint (a `Distance`'s length, an
    /// `Angle`'s degrees, a `Radius`'s radius) — a literal number or a
    /// named-parameter reference resolved through `Scene::named_parameters` at solve time by
    /// `parametric_solve::build_constraint`). `None` for every purely-geometric
    /// kind (Coincident, Horizontal, Vertical, Parallel, Perpendicular,
    /// Equal, Tangent).
    pub driving_param: Option<DrivingValue>,
    /// Lets a user suppress a constraint without losing it — a re-solve
    /// skips a disabled constraint entirely.
    pub enabled: bool,
    /// Standard graph node retained in place because its group also contains
    /// graph features that are not safe to rebuild independently.
    pub native_origin: Option<NativeConstraintOrigin>,
    /// Original point positions for a standard rigid set. This is rebuilt
    /// from the associative graph on open and never stored separately.
    pub rigid_points: Vec<(ParametricRef, Vector3)>,
    /// Standard distance direction mode and vector. A third entry in `refs`
    /// identifies the direction line for the line-relative modes.
    pub distance_direction_type: u8,
    pub distance_direction: Option<Vector3>,
    /// World-space datum direction captured for Horizontal/Vertical. Native
    /// files store the same vector on the connected constrained datum line.
    /// `None` keeps legacy world-X/world-Y behavior.
    pub axis_direction: Option<Vector3>,
    /// Which of the four directed sectors an angular constraint measures.
    pub angle_sector: u8,
}

/// A constraint scope: model space or one block definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParametricScope {
    ModelSpace,
    /// A block definition's `BlockRecord` handle — matches
    /// `BlockEditSession::br_handle`
    /// (`src/modules/draw/modify/block_edit.rs`).
    Block(Handle),
}

impl ParametricScope {
    /// The owner handle under which this scope is persisted.
    pub fn owner_handle(&self, document: &document::Document) -> Handle {
        match self {
            ParametricScope::ModelSpace => document.header.model_space_block_handle,
            ParametricScope::Block(handle) => *handle,
        }
    }
}

/// Lazy reverse index snapshot for [`ParametricConstraintSet::touch_index`]:
/// `(recorded constraint count, entity handle → positions into `constraints`)`.
type TouchIndex = std::cell::RefCell<Option<(usize, std::collections::HashMap<Handle, Vec<u32>>)>>;

/// Every constraint decoded from one standard graph scope. Solver state is rebuilt
/// on demand and is not stored here.
#[derive(Debug)]
pub struct ParametricConstraintSet {
    pub scope: ParametricScope,
    pub constraints: Vec<ParametricConstraint>,
    next_id: ConstraintId,
    /// Parameters owned by this standard block scope. Model-space and
    /// command-created constraints continue to use the drawing parameter
    /// table; block definitions need their own namespace because identical
    /// parameter names may legitimately occur in different blocks.
    pub local_parameters: crate::named_parameters::ParameterTable,
    pub retained_standard_groups: Vec<Handle>,
    /// The dynamic dimension that shows a dimensional constraint, by id.
    pub dimensions: std::collections::HashMap<ConstraintId, Handle>,
    /// Cached total remaining degrees of freedom, summed across every
    /// independent solve partition in this scope — updated by
    /// `parametric_solve::solve_scope` each time this set is resolved. `None`
    /// until the first resolve (e.g. right after loading from disk, before
    /// any edit has touched this scope yet). The status badge reads this
    /// rather than recomputing it every frame. Not persisted:
    /// it's a derived cache, not real constraint state.
    pub dof: Option<usize>,
    /// Cached redundant/conflicting constraints found by the last resolve.
    /// Also a derived cache, not
    /// persisted; a `ConflictResolverPanel` reads this rather than calling
    /// `ocs_constraints::diagnosis::classify_redundant` itself.
    pub conflicts: Vec<(ConstraintId, ocs_constraints::diagnosis::RedundancyKind)>,
    /// Lazy reverse index for [`Self::constraints_referencing`] and
    /// [`Self::constraints_touching`]: entity handle → positions into
    /// `constraints`, one entry per constraint however many of its refs name
    /// the entity. `None` means "not built yet" and is rebuilt
    /// unconditionally on the next query; a built index is rebuilt whenever
    /// `constraints.len()` differs from the recorded length (the `constraints`
    /// field is `pub`, so external pushes/removes are covered by the length
    /// check; `constraints_touching` filters `enabled` at query time, so
    /// in-place enable toggles never stale the recorded positions). The only
    /// known in-place mutation of `refs` (and hence of the handle keys) is the
    /// Save Block As path in `app/block_editor.rs`, which rewrites
    /// `refs[].entity` on *clones* of live sets and then installs them; the
    /// manual `Clone` impl resets this field to `None` so a clone always
    /// rebuilds from its own (possibly rewritten) contents. Derived cache,
    /// not persisted.
    touch_index: TouchIndex,
    /// Cached [`Self::connected_handles`] result, keyed by the seed list, the
    /// curve-relation mode, and a cheap content fingerprint of the whole
    /// constraint list: per constraint `(id, kind, enabled, refs)`. The
    /// fingerprint is O(total constraints + total refs) per validation —
    /// negligible next to a solve — and makes enable/disable *swaps* of
    /// equal count (properties-panel toggles between drags) a guaranteed
    /// miss, unlike a mere enabled-count key. `refs`/`kind` are never
    /// mutated in place on live sets (grep-verified: only clones get their
    /// refs rewritten, in `app/block_editor.rs`), but fingerprinting them
    /// anyway keeps the key airtight without needing invalidation hooks.
    /// Lets a grip drag reuse the previous frame's connectivity while the
    /// touched handle set and the constraint set are unchanged. Derived
    /// cache, not persisted.
    connected_cache: std::cell::RefCell<Option<ConnectedHandles>>,
}

/// See [`ParametricConstraintSet::connected_cache`].
#[derive(Debug)]
struct ConnectedHandles {
    /// `(id, kind, enabled, refs)` for every constraint in list order —
    /// the content fingerprint the cache is keyed on.
    fingerprint: Vec<(ConstraintId, ConstraintKind, bool, Vec<ParametricRef>)>,
    include_curve_relations: bool,
    seeds: Vec<Handle>,
    connected: Vec<Handle>,
}

impl Clone for ParametricConstraintSet {
    /// Copies every state field; the two derived caches (`touch_index`,
    /// `connected_cache`) are reset to `None` and rebuild lazily from this
    /// clone's own contents on first query. Required because the Save Block
    /// As path (`app/block_editor.rs`) clones live sets, rewrites
    /// `refs[].entity` in place (length unchanged, so a length-keyed rebuild
    /// would miss), then installs the clones as the live sets.
    fn clone(&self) -> Self {
        Self {
            scope: self.scope,
            constraints: self.constraints.clone(),
            next_id: self.next_id,
            local_parameters: self.local_parameters.clone(),
            retained_standard_groups: self.retained_standard_groups.clone(),
            dimensions: self.dimensions.clone(),
            dof: self.dof,
            conflicts: self.conflicts.clone(),
            touch_index: std::cell::RefCell::new(None),
            connected_cache: std::cell::RefCell::new(None),
        }
    }
}

impl ParametricConstraintSet {
    pub fn new(scope: ParametricScope) -> Self {
        Self {
            scope,
            constraints: Vec::new(),
            next_id: 0,
            local_parameters: crate::named_parameters::ParameterTable::new(),
            retained_standard_groups: Vec::new(),
            dimensions: std::collections::HashMap::new(),
            dof: None,
            conflicts: Vec::new(),
            touch_index: std::cell::RefCell::new(None),
            connected_cache: std::cell::RefCell::new(None),
        }
    }

    /// Appends a constraint, assigning it a fresh id unique within this set.
    pub fn add(
        &mut self,
        kind: ConstraintKind,
        refs: Vec<ParametricRef>,
        driving_param: Option<DrivingValue>,
    ) -> ConstraintId {
        let id = self.next_id;
        self.next_id += 1;
        self.constraints.push(ParametricConstraint {
            id,
            kind,
            refs,
            driving_param,
            enabled: true,
            native_origin: None,
            rigid_points: Vec::new(),
            distance_direction_type: 0,
            distance_direction: None,
            axis_direction: None,
            angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
        });
        id
    }

    /// Appends a Horizontal/Vertical constraint tied to an explicit datum
    /// direction rather than silently interpreting it in world coordinates.
    pub fn add_axis_constraint(
        &mut self,
        kind: ConstraintKind,
        refs: Vec<ParametricRef>,
        direction: Vector3,
    ) -> ConstraintId {
        let fallback = if kind == ConstraintKind::Vertical {
            Vector3::UNIT_Y
        } else {
            Vector3::UNIT_X
        };
        let direction = if direction.length_squared() > 1.0e-24 {
            direction.normalize()
        } else {
            fallback
        };
        let id = self.add(kind, refs, None);
        if let Some(constraint) = self.constraints.last_mut() {
            constraint.axis_direction = Some(direction);
        }
        id
    }

    pub fn contains_axis_constraint(
        &self,
        kind: ConstraintKind,
        refs: &[ParametricRef],
        direction: Vector3,
    ) -> bool {
        let fallback = if kind == ConstraintKind::Vertical {
            Vector3::UNIT_Y
        } else {
            Vector3::UNIT_X
        };
        let direction = if direction.length_squared() > 1.0e-24 {
            direction.normalize()
        } else {
            fallback
        };
        self.constraints.iter().any(|constraint| {
            if !constraint.enabled || constraint.kind != kind {
                return false;
            }
            let same_refs = constraint.refs == refs
                || (refs.len() == 2
                    && constraint.refs.len() == 2
                    && constraint.refs[0] == refs[1]
                    && constraint.refs[1] == refs[0]);
            if !same_refs {
                return false;
            }
            let existing = constraint.axis_direction.unwrap_or(fallback);
            existing.length_squared() > 1.0e-24
                && existing.normalize().dot(&direction).abs() >= 1.0 - 1.0e-10
        })
    }

    /// Removes a constraint by id. Returns whether one was actually removed.
    pub fn remove(&mut self, id: ConstraintId) -> bool {
        self.dimensions.remove(&id);
        let before = self.constraints.len();
        self.constraints.retain(|c| c.id != id);
        self.constraints.len() != before
    }

    pub fn get(&self, id: ConstraintId) -> Option<&ParametricConstraint> {
        self.constraints.iter().find(|c| c.id == id)
    }

    /// Every enabled constraint referencing `entity`.
    ///
    /// Backed by a lazily built reverse index (`touch_index`), so a query is
    /// O(1) index lookup plus O(k) for the `k` constraints referencing the
    /// entity, instead of the previous linear scan over every constraint.
    pub fn constraints_touching(
        &self,
        entity: Handle,
    ) -> impl Iterator<Item = &ParametricConstraint> {
        self.constraints_referencing(entity)
            .filter(|constraint| constraint.enabled)
    }

    /// Every constraint referencing `entity`, enabled or not — a read model
    /// has to report a kept-but-suppressed constraint as well as a live one.
    pub fn constraints_referencing(
        &self,
        entity: Handle,
    ) -> impl Iterator<Item = &ParametricConstraint> {
        {
            let mut index = self.touch_index.borrow_mut();
            let stale = index
                .as_ref()
                .is_none_or(|(len, _)| *len != self.constraints.len());
            if stale {
                let mut built: std::collections::HashMap<Handle, Vec<u32>> =
                    std::collections::HashMap::new();
                for (position, constraint) in self.constraints.iter().enumerate() {
                    for reference in &constraint.refs {
                        let positions = built.entry(reference.entity).or_default();
                        // A constraint may name the same entity more than
                        // once, adjacent or not; it is still one constraint
                        // on that entity.
                        if !positions.contains(&(position as u32)) {
                            positions.push(position as u32);
                        }
                    }
                }
                *index = Some((self.constraints.len(), built));
            }
        }
        let positions = self
            .touch_index
            .borrow()
            .as_ref()
            .and_then(|(_, index)| index.get(&entity))
            .cloned()
            .unwrap_or_default();
        positions
            .into_iter()
            .filter_map(move |position| self.constraints.get(position as usize))
    }

    /// Drops every constraint that references `entity` and returns the
    /// removed constraint ids.
    ///
    /// The dimension each removed constraint drew goes out of the map with it:
    /// a stale handle here would make a later block save reject a dimension
    /// that no longer exists.
    pub fn remove_all_touching(&mut self, entity: Handle) -> Vec<ConstraintId> {
        let (removed, kept): (Vec<_>, Vec<_>) = self
            .constraints
            .drain(..)
            .partition(|c| c.refs.iter().any(|r| r.entity == entity));
        self.constraints = kept;
        removed
            .into_iter()
            .map(|c| {
                self.dimensions.remove(&c.id);
                c.id
            })
            .collect()
    }

    /// Keeps the constraints on `entity` on the pieces they were put on while
    /// an edit turns `old` into `new`.
    ///
    /// A constraint names a vertex or a segment of a polyline by its number,
    /// and an edit that adds, drops or reorders vertices renumbers them. With
    /// `cut` set the edit also took material off the ends (FILLET, TRIM,
    /// BREAK), so an end that moved is no longer the point it was constrained
    /// at: holding on to it would pull the geometry back or drag its
    /// neighbours along. A constraint whose piece is gone is taken out and
    /// returned, together with the dimension it drew. `None`: nothing to do.
    pub fn follow_edit(
        &mut self,
        entity: Handle,
        old: &document::EntityType,
        new: &document::EntityType,
        cut: bool,
    ) -> Option<Vec<(ParametricConstraint, Option<Handle>)>> {
        let pieces = EditedPieces::new(old, new, cut)?;
        let mut changed = false;
        let mut removed = Vec::new();
        let dimensions = &mut self.dimensions;
        self.constraints.retain_mut(|constraint| {
            if !constraint.refs.iter().any(|r| r.entity == entity) {
                return true;
            }
            let followed: Option<Vec<ParametricRef>> = constraint
                .refs
                .iter()
                .map(|r| {
                    if r.entity == entity {
                        pieces.follow(*r, constraint.kind)
                    } else {
                        Some(*r)
                    }
                })
                .collect();
            let Some(followed) = followed else {
                let dimension = dimensions.remove(&constraint.id);
                removed.push((constraint.clone(), dimension));
                return false;
            };
            if followed != constraint.refs {
                changed = true;
                constraint.refs = followed;
            }
            true
        });
        (changed || !removed.is_empty()).then_some(removed)
    }

    /// Expand through enabled constraints from `seeds`. Whole-object
    /// translations follow point connections; grip previews include curve
    /// relations as well. The result depends only on the constraint list and
    /// the seeds — never on geometry — so it is memoised across grip-drag
    /// frames while those are unchanged (see `connected_cache`).
    pub fn connected_handles(
        &self,
        seeds: &[Handle],
        include_curve_relations: bool,
    ) -> Vec<Handle> {
        let fingerprint: Vec<(ConstraintId, ConstraintKind, bool, Vec<ParametricRef>)> = self
            .constraints
            .iter()
            .map(|constraint| {
                (
                    constraint.id,
                    constraint.kind,
                    constraint.enabled,
                    constraint.refs.clone(),
                )
            })
            .collect();
        if let Some(cached) = self.connected_cache.borrow().as_ref() {
            if cached.fingerprint == fingerprint
                && cached.include_curve_relations == include_curve_relations
                && cached.seeds == seeds
            {
                return cached.connected.clone();
            }
        }
        let mut ordered = seeds.to_vec();
        let mut found: std::collections::HashSet<_> = seeds.iter().copied().collect();
        loop {
            let mut added = false;
            for constraint in self.constraints.iter().filter(|constraint| {
                constraint.enabled
                    && (include_curve_relations
                        || matches!(
                            constraint.kind,
                            ConstraintKind::Coincident | ConstraintKind::PointOnCurve
                        ))
            }) {
                if !constraint
                    .refs
                    .iter()
                    .any(|reference| found.contains(&reference.entity))
                {
                    continue;
                }
                for reference in &constraint.refs {
                    if found.insert(reference.entity) {
                        ordered.push(reference.entity);
                        added = true;
                    }
                }
            }
            if !added {
                break;
            }
        }
        *self.connected_cache.borrow_mut() = Some(ConnectedHandles {
            fingerprint,
            include_curve_relations,
            seeds: seeds.to_vec(),
            connected: ordered.clone(),
        });
        ordered
    }
}

/// Resolves a [`ParametricRef`] to its current world-space point, for building
/// an `opencadkernel_constraints` `ParamStore` from live document geometry — the constraint
/// endpoint's equivalent of `dimension_assoc::resolve_reference`, restricted
/// to the marker conventions constraint endpoints actually use (whole-entity
/// `None`, an ordinary `source_points()` index, the `-3` center case, or a
/// bounded curve/segment midpoint, or a curved polyline-segment center).
///
/// Solver-side registration reads raw entity fields directly. This helper is
/// for UI-side consumers that need the current world-space position.
/// The single addressable point (marker `0`) of a point-like entity: the
/// node, insertion, or table origin the solver registers as its
/// `EntityGeom::Point` / text baseline start. `None` for curve entities,
/// whose marker `0` is a `source_points()` endpoint.
pub fn insertion_point(entity: &document::EntityType) -> Option<Vector3> {
    match entity {
        document::EntityType::Point(point) => Some(point.location),
        document::EntityType::Insert(insert) => Some(insert.insert_point),
        document::EntityType::Text(text) => Some(text.insertion_point),
        document::EntityType::MText(text) => Some(text.insertion_point),
        document::EntityType::AttributeDefinition(attribute) => Some(attribute.insertion_point),
        document::EntityType::AttributeEntity(attribute) => Some(attribute.insertion_point),
        document::EntityType::Table(table) => Some(table.insertion_point),
        _ => None,
    }
}

pub fn resolve_point(entity: &document::EntityType, marker: i32) -> Option<Vector3> {
    if marker == 0 {
        if let Some(point) = insertion_point(entity) {
            return Some(point);
        }
    }
    if marker == -3 {
        return match entity {
            document::EntityType::Circle(circle) => Some(circle.center_wcs()),
            document::EntityType::Arc(arc) => Some(arc.center_wcs()),
            document::EntityType::Ellipse(ellipse) => Some(ellipse.center),
            _ => None,
        };
    }
    if marker == -2 {
        let curve = crate::entities::curve::entity_curve(entity)?;
        if curve.is_closed() {
            return None;
        }
        let point = curve.point_at(0.5);
        return Some(Vector3::new(point[0], point[1], point[2]));
    }
    let reference = ParametricRef {
        entity: Handle::NULL,
        marker: Some(marker),
    };
    if let Some(segment) = reference.segment_center_index() {
        let planar = crate::entities::curve::entity_curve(entity)?;
        let curve = planar.curve.segments().into_iter().nth(segment)?;
        let ocs_geom::geom2d::Curve::Arc(arc) = curve else {
            return None;
        };
        let point = planar.plane.point_at(arc.centre);
        return Some(Vector3::new(point[0], point[1], point[2]));
    }
    if let Some(segment) = reference.segment_midpoint_index() {
        let planar = crate::entities::curve::entity_curve(entity)?;
        let curve = planar.curve.segments().into_iter().nth(segment)?;
        let point = planar.plane.point_at(curve.point_at(0.5));
        return Some(Vector3::new(point[0], point[1], point[2]));
    }
    if marker < 0 {
        return None;
    }
    let points = crate::entities::dimension::source_points::source_points(entity);
    // The closing segment of a closed polyline runs back to vertex 0, so its
    // end marker (one past the last vertex) names that vertex — the same wrap
    // the solver's `line_segment` applies.
    let index = match polyline_vertex_index(entity, marker as usize) {
        Some(index) => index,
        None => marker as usize,
    };
    points.get(index).copied()
}

/// What became of an entity's points and segments in an edit.
struct EditedPieces<'a> {
    old: &'a document::EntityType,
    new: &'a document::EntityType,
    old_segments: Vec<ocs_geom::geom2d::Curve>,
    new_segments: Vec<ocs_geom::geom2d::Curve>,
}

impl<'a> EditedPieces<'a> {
    /// `None` when every number still means what it meant before.
    fn new(old: &'a document::EntityType, new: &'a document::EntityType, cut: bool) -> Option<Self> {
        if std::mem::discriminant(old) != std::mem::discriminant(new) {
            return None;
        }
        let polyline = matches!(
            old,
            document::EntityType::LwPolyline(_) | document::EntityType::Polyline2D(_)
        );
        if !polyline
            && !matches!(old, document::EntityType::Line(_) | document::EntityType::Arc(_))
        {
            return None;
        }
        let segments = |entity: &document::EntityType| {
            polyline
                .then(|| crate::entities::curve::entity_curve(entity))
                .flatten()
                .map(|planar| planar.curve.segments())
                .unwrap_or_default()
        };
        let before = crate::entities::dimension::source_points::source_points(old);
        let after = crate::entities::dimension::source_points::source_points(new);
        let (old_segments, new_segments) = (segments(old), segments(new));
        let same = |a: &Vector3, b: &Vector3| (*a - *b).length_squared() <= COINCIDENT_EPSILON_SQ;
        let renumbered = before.len() != after.len()
            || old_segments.len() != new_segments.len()
            // The same points in another order, as REVERSE leaves them.
            || (before.iter().zip(&after).any(|(a, b)| !same(a, b))
                && before.iter().all(|a| after.iter().any(|b| same(a, b))));
        (cut || renumbered).then_some(Self {
            old,
            new,
            old_segments,
            new_segments,
        })
    }

    /// The reference to the same piece after the edit.
    fn follow(&self, reference: ParametricRef, kind: ConstraintKind) -> Option<ParametricRef> {
        let entity = reference.entity;
        // A size relation or a midpoint does not outlive a change of length:
        // it would undo the edit or resize the other object.
        let sized = matches!(
            kind,
            ConstraintKind::Equal | ConstraintKind::EqualDistance | ConstraintKind::Midpoint
        );
        let Some(marker) = reference.marker else {
            if let (true, Some(old), Some(new)) = (sized, line_length(self.old), line_length(self.new)) {
                return same_length(old, new).then_some(reference);
            }
            return Some(reference);
        };
        if let Some(index) = reference.segment_index() {
            let at = self.segment(index)?;
            let kept = !sized
                || same_length(self.old_segments[index].length(), self.new_segments[at].length());
            return kept.then(|| ParametricRef::segment(entity, at));
        }
        if let Some(index) = reference.segment_center_index() {
            return self
                .segment(index)
                .map(|at| ParametricRef::segment_center(entity, at));
        }
        let before = resolve_point(self.old, marker)?;
        let stays = |marker: i32| {
            resolve_point(self.new, marker)
                .is_some_and(|after| (after - before).length_squared() <= COINCIDENT_EPSILON_SQ)
        };
        if let Some(index) = reference.segment_midpoint_index() {
            let followed = ParametricRef::segment_midpoint(entity, self.segment(index)?);
            return stays(followed.marker?).then_some(followed);
        }
        if marker < 0 || stays(marker) {
            return stays(marker).then_some(reference);
        }
        let count = crate::entities::dimension::source_points::source_points(self.new).len();
        (0..count as i32)
            .filter(|&at| stays(at))
            .min_by_key(|&at| (at - marker).abs())
            .map(|at| ParametricRef::point(entity, at))
    }

    /// The new segment that lies on the old one, the longest when an edit
    /// split it.
    fn segment(&self, index: usize) -> Option<usize> {
        let old = self.old_segments.get(index)?;
        self.new_segments
            .iter()
            .enumerate()
            .filter_map(|(at, new)| {
                let shared = shared_length(old, new);
                (shared > COINCIDENT_EPSILON_SQ.sqrt()).then_some((at, shared))
            })
            .max_by(|(a, x), (b, y)| {
                // Equal lengths: the segment with the nearest number.
                x.total_cmp(y)
                    .then_with(|| b.abs_diff(index).cmp(&a.abs_diff(index)))
            })
            .map(|(at, _)| at)
    }
}

fn same_length(a: f64, b: f64) -> bool {
    (a - b).abs() <= COINCIDENT_EPSILON_SQ.sqrt()
}

fn line_length(entity: &document::EntityType) -> Option<f64> {
    match entity {
        document::EntityType::Line(line) => Some((line.end - line.start).length()),
        _ => None,
    }
}

/// The length `a` and `b` have in common: two straight segments on one line,
/// or two arcs on one circle. Zero when they lie apart.
fn shared_length(a: &ocs_geom::geom2d::Curve, b: &ocs_geom::geom2d::Curve) -> f64 {
    use ocs_geom::geom2d::Curve;
    let epsilon = COINCIDENT_EPSILON_SQ.sqrt();
    match (a, b) {
        (Curve::Line(_), Curve::Line(_)) => {
            let [start, end] = [a.point_at(0.0), a.point_at(1.0)];
            let along = [end[0] - start[0], end[1] - start[1]];
            let length = along[0].hypot(along[1]);
            if length <= epsilon {
                return 0.0;
            }
            let along = [along[0] / length, along[1] / length];
            let mut stations = [0.0; 2];
            for (station, t) in stations.iter_mut().zip([0.0, 1.0]) {
                let point = b.point_at(t);
                let from = [point[0] - start[0], point[1] - start[1]];
                if (from[0] * along[1] - from[1] * along[0]).abs() > epsilon {
                    return 0.0;
                }
                *station = from[0] * along[0] + from[1] * along[1];
            }
            let [low, high] = [stations[0].min(stations[1]), stations[0].max(stations[1])];
            (high.min(length) - low.max(0.0)).max(0.0)
        }
        (Curve::Arc(x), Curve::Arc(y)) => {
            let apart = (x.centre[0] - y.centre[0]).hypot(x.centre[1] - y.centre[1]);
            if apart > epsilon || (x.radius - y.radius).abs() > epsilon {
                return 0.0;
            }
            // Both run counter-clockwise from their start angle.
            let turn = std::f64::consts::TAU;
            let sweep = x.end_angle - x.start_angle;
            let start = (y.start_angle - x.start_angle).rem_euclid(turn);
            let end = start + (y.end_angle - y.start_angle);
            let shared = |low: f64, high: f64| (high.min(sweep) - low.max(0.0)).max(0.0);
            x.radius * (shared(start, end) + shared(start - turn, end - turn))
        }
        _ => 0.0,
    }
}

/// `marker` as a vertex index of a polyline, wrapping the closing segment's
/// end (one past the last vertex) onto vertex 0 when the polyline is closed.
/// `None` for anything that is not a 2D polyline.
pub fn polyline_vertex_index(entity: &document::EntityType, marker: usize) -> Option<usize> {
    let (count, closed) = match entity {
        document::EntityType::LwPolyline(polyline) => (polyline.vertices.len(), polyline.is_closed),
        document::EntityType::Polyline2D(polyline) => {
            (polyline.vertices.len(), polyline.is_closed())
        }
        _ => return None,
    };
    Some(if closed && marker == count && count > 0 {
        0
    } else {
        marker
    })
}

/// Below this squared distance (1e-6 world units), two points count as
/// already coincident for [`nearest_parametric_point`]'s purposes.
pub const COINCIDENT_EPSILON_SQ: f64 = 1.0e-12;

/// Addressable constraint points for one entity, in the same marker space
/// used by persistent constraint references.
pub fn parametric_point_candidates(entity: &document::EntityType) -> Vec<(i32, Vector3)> {
    let mut points: Vec<_> = crate::entities::dimension::source_points::source_points(entity)
        .into_iter()
        .enumerate()
        .map(|(marker, point)| (marker as i32, point))
        .collect();
    // A node / insertion point is a constraint point too (the reference
    // fixes a POINT via NODe and TEXT via INSert), and these entities have
    // no `source_points()` to collide with marker `0`.
    if let Some(point) = insertion_point(entity) {
        points.push((0, point));
    }
    match entity {
        document::EntityType::Circle(circle) => points.push((-3, circle.center_wcs())),
        document::EntityType::Arc(arc) => points.push((-3, arc.center_wcs())),
        document::EntityType::Ellipse(ellipse) => points.push((-3, ellipse.center)),
        _ => {}
    }

    if matches!(
        entity,
        document::EntityType::Line(_)
            | document::EntityType::Arc(_)
            | document::EntityType::Spline(_)
            | document::EntityType::Ellipse(_)
    ) {
        if let Some(curve) = crate::entities::curve::entity_curve(entity) {
            if !curve.is_closed() {
                let point = curve.point_at(0.5);
                points.push((-2, Vector3::new(point[0], point[1], point[2])));
            }
        }
    }

    if matches!(
        entity,
        document::EntityType::LwPolyline(_) | document::EntityType::Polyline2D(_)
    ) {
        if let Some(planar) = crate::entities::curve::entity_curve(entity) {
            points.extend(
                planar
                    .curve
                    .segments()
                    .into_iter()
                    .enumerate()
                    .map(|(index, curve)| {
                        let point = planar.plane.point_at(curve.point_at(0.5));
                        (
                            POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE - index as i32,
                            Vector3::new(point[0], point[1], point[2]),
                        )
                    }),
            );
        }
    }
    points
}

pub fn is_parametric_point_near(entity: &document::EntityType, point: Vector3) -> bool {
    parametric_point_candidates(entity)
        .into_iter()
        .any(|(_, candidate)| (candidate - point).length_squared() <= COINCIDENT_EPSILON_SQ)
}

/// Finds the addressable entity point nearest a snapped world position.
/// Returns `None` when no point in the scope is within the coincidence
/// tolerance.
pub fn nearest_parametric_point(
    document: &document::Document,
    scope: ParametricScope,
    world_point: Vector3,
    exclude: Option<Handle>,
) -> Option<ParametricRef> {
    let owner = scope.owner_handle(document);
    let mut best: Option<(f64, ParametricRef)> = None;
    let mut consider = |handle: Handle, marker: i32, point: Vector3| {
        let dx = point.x - world_point.x;
        let dy = point.y - world_point.y;
        let dz = point.z - world_point.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq <= COINCIDENT_EPSILON_SQ && best.as_ref().is_none_or(|(d, _)| dist_sq < *d) {
            best = Some((dist_sq, ParametricRef::point(handle, marker)));
        }
    };
    for candidate in document.entities() {
        let common = candidate.common();
        if common.owner_handle != owner || Some(common.handle) == exclude {
            continue;
        }
        for (marker, point) in parametric_point_candidates(candidate) {
            consider(common.handle, marker, point);
        }
    }
    best.map(|(_, r)| r)
}

/// Resolve a point pick within one explicitly selected entity.  This keeps two
/// different endpoints at the same world coordinate distinguishable.
pub fn nearest_parametric_point_on_entity(
    document: &document::Document,
    scope: ParametricScope,
    handle: Handle,
    world_point: Vector3,
) -> Option<ParametricRef> {
    let entity = document.get_entity(handle)?;
    if entity.common().owner_handle != scope.owner_handle(document) {
        return None;
    }
    parametric_point_candidates(entity)
        .into_iter()
        .filter_map(|(marker, point)| {
            let distance = (point - world_point).length_squared();
            (distance <= COINCIDENT_EPSILON_SQ)
                .then_some((distance, ParametricRef::point(handle, marker)))
        })
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, reference)| reference)
}

/// Resolve the whole curve or the picked polyline segment used by a
/// point-to-curve Coincident relation.
pub fn parametric_curve_ref_for_pick(
    document: &document::Document,
    scope: ParametricScope,
    handle: Handle,
    world_point: Vector3,
) -> Option<ParametricRef> {
    let entity = document.get_entity(handle)?;
    if entity.common().owner_handle != scope.owner_handle(document) {
        return None;
    }
    match entity {
        document::EntityType::Line(_)
        | document::EntityType::Circle(_)
        | document::EntityType::Arc(_)
        | document::EntityType::Ellipse(_)
        | document::EntityType::Spline(_) => Some(ParametricRef::whole(handle)),
        document::EntityType::LwPolyline(_) | document::EntityType::Polyline2D(_) => {
            let segments = crate::entities::curve::entity_curve_xy(entity)?.segments();
            ocs_geom::geom2d::nearest_of(segments.iter(), [world_point.x, world_point.y])
                .map(|(index, _)| ParametricRef::segment(handle, index))
        }
        _ => None,
    }
}

impl ConstraintKind {
    /// Per-kind visibility bit used by CONSTRAINTBARMODE for the standard
    /// geometric-constraint family. Helper relations which have no standard
    /// bit stay visible under the normal display policy.
    pub const fn bar_mode_bit(self) -> Option<i16> {
        match self {
            Self::Horizontal => Some(1),
            Self::Vertical => Some(2),
            Self::Perpendicular => Some(4),
            Self::Parallel => Some(8),
            Self::Tangent => Some(16),
            Self::Smooth => Some(32),
            Self::Coincident => Some(64),
            Self::Concentric => Some(128),
            Self::Colinear => Some(256),
            Self::Symmetric => Some(512),
            Self::Equal => Some(1024),
            Self::Fixed => Some(2048),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Coincident => "Coincident",
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Parallel => "Parallel",
            Self::Perpendicular => "Perpendicular",
            Self::Equal => "Equal",
            Self::Distance => "Distance",
            Self::Angle => "Angle",
            Self::Angle3Point => "3-point angle",
            Self::Radius => "Radius",
            Self::Tangent => "Tangent",
            Self::Smooth => "Smooth",
            Self::Concentric => "Concentric",
            Self::CenterPoint => "Center point",
            Self::Colinear => "Collinear",
            Self::Midpoint => "Midpoint",
            Self::Fixed => "Fixed",
            Self::PointOnCurve => "Point on curve",
            Self::EqualDistance => "Equal distance",
            Self::Symmetric => "Symmetric",
            Self::Diameter => "Diameter",
            Self::DistanceX => "Horizontal distance",
            Self::DistanceY => "Vertical distance",
            Self::DistanceDirected => "Directed distance",
            Self::Normal => "Normal",
            Self::RigidSet => "Rigid set",
        }
    }

    /// The short symbol a constraint glyph shows — matches the existing
    /// ribbon icons (`crate::modules::parametric::{tools,value}`) for
    /// the kinds that have a one-click button, so the same glyph means the
    /// same thing in both places.
    pub fn glyph_symbol(&self) -> &'static str {
        match self {
            ConstraintKind::Coincident => "≡",
            ConstraintKind::Horizontal => "—",
            ConstraintKind::Vertical => "│",
            ConstraintKind::Parallel => "∥",
            ConstraintKind::Perpendicular => "⊥",
            ConstraintKind::Equal => "=",
            ConstraintKind::Distance => "↔",
            ConstraintKind::Angle => "∠",
            ConstraintKind::Angle3Point => "∠₃",
            ConstraintKind::Radius => "R",
            ConstraintKind::Tangent => "T",
            ConstraintKind::Smooth => "G²",
            ConstraintKind::Concentric => "◎",
            ConstraintKind::CenterPoint => "⊕",
            ConstraintKind::Colinear => "L",
            ConstraintKind::Midpoint => "M",
            ConstraintKind::Fixed => "F",
            ConstraintKind::PointOnCurve => "∈",
            ConstraintKind::EqualDistance => "≐",
            ConstraintKind::Symmetric => "S",
            ConstraintKind::Diameter => "⌀",
            ConstraintKind::DistanceX => "↔ₓ",
            ConstraintKind::DistanceY => "↔ᵧ",
            ConstraintKind::DistanceDirected => "↗",
            ConstraintKind::Normal => "⊾",
            ConstraintKind::RigidSet => "▣",
        }
    }
}

/// Fixed draws a padlock (`src/ui/overlay.rs`), the way the reference bar
/// does: the plain symbol for a held curve or segment, this variant when one
/// addressable point is held (white lock with the point marker).
pub const FIXED_POINT_GLYPH: &str = "F·";

pub fn fixed_glyph_label(constraint: &ParametricConstraint) -> &'static str {
    let point = constraint
        .refs
        .first()
        .is_some_and(|reference| reference.marker.is_some() && reference.segment_index().is_none());
    if point {
        FIXED_POINT_GLYPH
    } else {
        ConstraintKind::Fixed.glyph_symbol()
    }
}

/// Vertical draws the reference bar's axis mark (`src/ui/overlay.rs`): the
/// plain symbol for an object, this variant — with the point marker — for a
/// two-point relation.
pub const VERTICAL_POINTS_GLYPH: &str = "│·";

pub fn vertical_glyph_label(constraint: &ParametricConstraint) -> &'static str {
    if constraint.refs.len() == 2 {
        VERTICAL_POINTS_GLYPH
    } else {
        ConstraintKind::Vertical.glyph_symbol()
    }
}

/// The full glyph text for one constraint: its symbol, plus the driving
/// value for a dimensional kind (Distance/Angle/Radius).
pub fn glyph_label(constraint: &ParametricConstraint) -> String {
    match (constraint.kind, &constraint.driving_param) {
        (
            ConstraintKind::Angle | ConstraintKind::Angle3Point,
            Some(DrivingValue::Literal(value)),
        ) => {
            let degrees = crate::entities::common::unit_context().aunits == 0;
            let mark = if degrees { "°" } else { "" };
            let text = constraint_angle_text(*value, 1);
            format!("{} {text}{mark}", constraint.kind.glyph_symbol())
        }
        (_, Some(DrivingValue::Literal(value))) => {
            let text = constraint_length_text(*value);
            format!("{} {text}", constraint.kind.glyph_symbol())
        }
        // A named reference has no single resolved number to show without
        // threading `ParameterTable` into every glyph-render call site
        // (`src/ui/overlay.rs`) — showing the name itself is enough for now;
        // stage 4's parameters panel is the natural place to reconsider this
        // once a named `driving_param` can actually be authored through the
        // UI (nothing can yet — this arm exists so the match is exhaustive
        // and correct ahead of that UI, not because it's reachable today).
        (_, Some(DrivingValue::Named(name))) => {
            format!("{} {name}", constraint.kind.glyph_symbol())
        }
        (_, None) => constraint.kind.glyph_symbol().to_string(),
    }
}

/// World-space anchor and outward direction for a constraint glyph.
pub fn glyph_placement(
    document: &document::Document,
    constraint: &ParametricConstraint,
) -> Option<(Vector3, Vector3)> {
    glyph_placements(document, constraint).into_iter().next()
}

fn glyph_placement_for_reference(
    document: &document::Document,
    r: ParametricRef,
) -> Option<(Vector3, Vector3)> {
    let entity = document.get_entity(r.entity)?;
    let line_midpoint = |line: &document::entities::Line| {
        Vector3::new(
            (line.start.x + line.end.x) * 0.5,
            (line.start.y + line.end.y) * 0.5,
            (line.start.z + line.end.z) * 0.5,
        )
    };
    let segment_normal = |start: Vector3, end: Vector3| {
        let direction = Vector3::new(-(end.y - start.y), end.x - start.x, 0.0);
        if direction.length_squared() > 1e-24 {
            direction
        } else {
            Vector3::UNIT_Y
        }
    };
    let line_normal = |line: &document::entities::Line| segment_normal(line.start, line.end);
    if r.directional_axis().is_some() {
        let [start, end] = directional_axis_endpoints(entity, r)?;
        let anchor = (start + end) * 0.5;
        return Some((anchor, segment_normal(start, end)));
    }
    if let Some(segment) = r.segment_center_index() {
        let planar = crate::entities::curve::entity_curve(entity)?;
        let curve = planar.curve.segments().into_iter().nth(segment)?;
        let on_arc = planar.plane.point_at(curve.point_at(0.5));
        let ocs_geom::geom2d::Curve::Arc(arc) = curve else {
            return None;
        };
        let center = planar.plane.point_at(arc.centre);
        let center = Vector3::new(center[0], center[1], center[2]);
        let on_arc = Vector3::new(on_arc[0], on_arc[1], on_arc[2]);
        return Some((on_arc, on_arc - center));
    }
    if let Some(segment) = r.segment_index() {
        let anchor = resolve_point(
            entity,
            POLYLINE_SEGMENT_MIDPOINT_MARKER_BASE - segment as i32,
        )?;
        let [start, end] = constraint_segment_endpoints(document, r)?;
        return Some((anchor, segment_normal(start, end)));
    }
    match (entity, r.marker) {
        (document::EntityType::Line(line), None) => Some((line_midpoint(line), line_normal(line))),
        (document::EntityType::Circle(circle), None | Some(-3)) => {
            let center = circle.center_wcs();
            let anchor = circle.point_at_angle_wcs(0.0);
            Some((anchor, anchor - center))
        }
        (document::EntityType::Arc(arc), None | Some(-3)) => {
            let center = arc.center_wcs();
            let anchor = arc.midpoint_wcs();
            Some((anchor, anchor - center))
        }
        (document::EntityType::Ellipse(ellipse), None | Some(-3)) => {
            let anchor = ellipse.center + ellipse.major_axis;
            Some((anchor, ellipse.major_axis))
        }
        (document::EntityType::Line(line), Some(marker)) => {
            let anchor = resolve_point(entity, marker)?;
            let direction = anchor - line_midpoint(line);
            Some((
                anchor,
                if direction.length_squared() > 1e-24 {
                    direction
                } else {
                    line_normal(line)
                },
            ))
        }
        (document::EntityType::Arc(arc), Some(marker)) => {
            let anchor = resolve_point(entity, marker)?;
            let direction = anchor - arc.center_wcs();
            Some((
                anchor,
                if direction.length_squared() > 1e-24 {
                    direction
                } else {
                    Vector3::UNIT_Y
                },
            ))
        }
        (_, Some(marker)) => {
            let anchor = resolve_point(entity, marker)?;
            Some((anchor, Vector3::UNIT_Y))
        }
        _ => None,
    }
}

pub fn glyph_placements(
    document: &document::Document,
    constraint: &ParametricConstraint,
) -> Vec<(Vector3, Vector3)> {
    // Relations the reference marks on every object they join.
    if matches!(
        constraint.kind,
        ConstraintKind::Parallel | ConstraintKind::Symmetric | ConstraintKind::Equal
    ) {
        return constraint
            .refs
            .iter()
            .filter_map(|reference| glyph_placement_for_reference(document, *reference))
            .collect();
    }

    let Some(first) = constraint.refs.first().copied() else {
        return Vec::new();
    };
    let fallback = glyph_placement_for_reference(document, first);
    if matches!(
        constraint.kind,
        ConstraintKind::Perpendicular | ConstraintKind::Tangent
    ) {
        if let [first, second, ..] = constraint.refs.as_slice() {
            if let (Some(first_curve), Some(second_curve), Some((anchor, outward))) = (
                constraint_reference_curve_xy(document, *first),
                constraint_reference_curve_xy(document, *second),
                fallback,
            ) {
                if let Some(crossing) = ocs_geom::geom2d::intersect(
                    &first_curve,
                    &second_curve,
                    ocs_geom::geom2d::Tolerance::default(),
                )
                .into_iter()
                .next()
                {
                    return vec![(
                        Vector3::new(crossing.point[0], crossing.point[1], anchor.z),
                        outward,
                    )];
                }
            }
        }
    }

    fallback.into_iter().collect()
}

/// World-space locations that explain what a hovered constraint acts on.
/// Point constraints expose their referenced point directly; curve relations
/// expose the contact or intersection that makes the relation visible.
fn constraint_segment_endpoints(
    document: &document::Document,
    reference: ParametricRef,
) -> Option<[Vector3; 2]> {
    let segment = reference.segment_index()?;
    let entity = document.get_entity(reference.entity)?;
    let points = crate::entities::dimension::source_points::source_points(entity);
    let closed = match entity {
        document::EntityType::LwPolyline(polyline) => polyline.is_closed,
        document::EntityType::Polyline2D(polyline) => polyline.is_closed(),
        _ => return None,
    };
    let first = *points.get(segment)?;
    let second = if segment + 1 < points.len() {
        points[segment + 1]
    } else if closed {
        *points.first()?
    } else {
        return None;
    };
    Some([first, second])
}

pub fn constraint_reference_curve_xy(
    document: &document::Document,
    reference: ParametricRef,
) -> Option<ocs_geom::geom2d::Curve> {
    let entity = document.get_entity(reference.entity)?;
    if reference.directional_axis().is_some() {
        let [start, end] = directional_axis_endpoints(entity, reference)?;
        return Some(ocs_geom::geom2d::Curve::Line(ocs_geom::geom2d::Line {
            start: [start.x, start.y],
            end: [end.x, end.y],
        }));
    }
    let curve = crate::entities::curve::entity_curve_xy(entity)?;
    reference
        .segment_index()
        .map(|index| curve.segments().into_iter().nth(index))
        .unwrap_or(Some(curve))
}

pub fn constraint_hover_points(
    document: &document::Document,
    constraint: &ParametricConstraint,
) -> Vec<Vector3> {
    let mut points = Vec::new();
    let push_unique = |points: &mut Vec<Vector3>, point: Vector3| {
        if point.x.is_finite()
            && point.y.is_finite()
            && point.z.is_finite()
            && !points
                .iter()
                .any(|existing| (*existing - point).length_squared() <= 1.0e-12)
        {
            points.push(point);
        }
    };

    for reference in &constraint.refs {
        let Some(marker) = reference.marker else {
            continue;
        };
        let Some(entity) = document.get_entity(reference.entity) else {
            continue;
        };
        if let Some(point) = resolve_point(entity, marker) {
            push_unique(&mut points, point);
        }
    }

    if matches!(
        constraint.kind,
        ConstraintKind::Perpendicular | ConstraintKind::Tangent
    ) {
        if let [first, second, ..] = constraint.refs.as_slice() {
            if let (Some(first_curve), Some(second_curve)) = (
                constraint_reference_curve_xy(document, *first),
                constraint_reference_curve_xy(document, *second),
            ) {
                let elevation = glyph_placement(document, constraint)
                    .map(|(anchor, _)| anchor.z)
                    .unwrap_or(0.0);
                for crossing in ocs_geom::geom2d::intersect(
                    &first_curve,
                    &second_curve,
                    ocs_geom::geom2d::Tolerance::default(),
                ) {
                    push_unique(
                        &mut points,
                        Vector3::new(crossing.point[0], crossing.point[1], elevation),
                    );
                }
            }
        }
    }

    points
}
