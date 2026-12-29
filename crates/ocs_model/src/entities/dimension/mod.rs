use document::entities::{
    Dimension, DimensionAligned, DimensionAngular2Ln, DimensionAngular3Pt, DimensionArc,
    DimensionBase, DimensionDiameter, DimensionLargeRadial, DimensionLinear, DimensionOrdinate,
    DimensionRadius,
};
use glam::{DVec3, Vec3};

use crate::entities::common::{
    center_grip, edit_angle_prop as edit_angle, edit_factor_prop as edit_factor, edit_prop as edit,
    lineweight_label, lineweight_options, parse_prop, ro_prop as ro, square_grip, PropKind,
};
use crate::entities::traits::{Grippable, PropertyEditable, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::tess_util::aci_to_rgba;
use crate::display::dim_geom::{
    add_polyline, add_segment, append_arrow, normalized_or, ArrowKind, DimGeom,
};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::{SnapHint, TangentGeom, WireModel};
use crate::t;
use document::entities::{MText, Text};
use document::tables::DimStyle;
use document::types::{Color as AcadColor, Vector3};
use document::{Document, EntityType, Handle};

pub fn dimension_text_override(base: &DimensionBase) -> Option<&str> {
    base.user_text
        .as_deref()
        .or_else(|| (!base.text.is_empty()).then_some(base.text.as_str()))
}

pub fn set_dimension_text_override(base: &mut DimensionBase, text: Option<String>) {
    base.text = text.clone().unwrap_or_default();
    base.user_text = text;
}

/// Recompute the fields a script cannot set: the base definition point and
/// the stored measurement, exactly as grip edits do.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn normalize_scripted_dimension(dim: &mut Dimension) {
    let definition_point = dimension_definition_point(dim);
    dim.base_mut().definition_point = definition_point;
    dim.base_mut().actual_measurement = dim.stored_measurement();
}

pub fn dimension_definition_point(dim: &Dimension) -> document::types::Vector3 {
    match dim {
        Dimension::Aligned(d) => d.definition_point,
        Dimension::Linear(d) => d.definition_point,
        Dimension::Radius(d) => d.definition_point,
        Dimension::Diameter(d) => d.definition_point,
        Dimension::Angular2Ln(d) => d.definition_point,
        Dimension::Angular3Pt(d) => d.definition_point,
        Dimension::Ordinate(d) => d.definition_point,
        Dimension::Arc(d) => d.definition_point,
        Dimension::LargeRadial(d) => d.definition_point,
    }
}

mod baked;
pub mod build;
pub mod radial_source;
pub mod source_points;
mod format;
mod geometry;
mod grips;
mod ocs;
mod props;
mod style;
mod style_props;
mod text_layout;

pub use self::baked::*;
pub use self::grips::keep_dimension_line_with_text;
pub use self::grips::dimension_text_grip_id;
pub use self::format::*;
pub use self::geometry::*;
pub use self::ocs::*;
pub use self::props::*;
pub use self::style::*;
pub use self::style_props::*;
pub use self::style_props::style_sections;
pub use self::text_layout::*;

#[cfg(test)]
mod angular_unit_tests;
#[cfg(test)]
mod arc_symbol_tests;
#[cfg(test)]
mod arch_format_tests;
#[cfg(test)]
mod arrow_tip_grips_tests;
#[cfg(test)]
mod dim_color_override_tests;
#[cfg(test)]
mod dimtad_tests;
#[cfg(test)]
mod dim_text_height_tests;
#[cfg(test)]
mod dimtmove_leader_tests;
#[cfg(test)]
mod limits_format_tests;
#[cfg(test)]
mod scientific_format_tests;
#[cfg(test)]
mod text_width_factor_tests;
#[cfg(test)]
mod text_wrap_tests;
#[cfg(test)]
mod ucs_text_tests;
#[cfg(test)]
mod ordinate_leader_tests;
#[cfg(test)]
mod ordinate_leader_shape_tests;

/// The dimension an entity is, if it is one. The variant holds it boxed, so
/// a pattern cannot reach into it; match on this instead.
pub fn as_dimension(
    entity: &document::EntityType,
) -> Option<&document::entities::Dimension> {
    match entity {
        document::EntityType::Dimension(dimension) => Some(dimension),
        _ => None,
    }
}

/// [`as_dimension`], mutably.
pub fn as_dimension_mut(
    entity: &mut document::EntityType,
) -> Option<&mut document::entities::Dimension> {
    match entity {
        document::EntityType::Dimension(dimension) => Some(dimension),
        _ => None,
    }
}

/// The layer the reference keeps dynamic dimensions on; an annotational
/// dimensional constraint sits on an ordinary layer instead.
pub const DYNAMIC_DIMENSION_LAYER: &str = "*ADSK_CONSTRAINTS";

/// Whether `layer` holds dynamic dimensions. Drawings from the first
/// parametric release keep them on `*LayerNameForDynamicConstraint`.
pub fn is_dynamic_dimension_layer(layer: &str) -> bool {
    layer.eq_ignore_ascii_case(DYNAMIC_DIMENSION_LAYER)
        || layer.eq_ignore_ascii_case("*LayerNameForDynamicConstraint")
}

/// World transform of a dimension's picture placement, or None when it is
/// the identity (the usual case: OCS bakes its pictures in place).
pub fn dimension_picture_placement(
    base: &document::entities::dimension::DimensionBase,
) -> Option<document::types::Transform> {
    let insert = crate::entities::block_ref::dimension_picture_insert(base, String::new());
    let p = insert.insert_point;
    let identity = p.x.abs() < 1e-9
        && p.y.abs() < 1e-9
        && p.z.abs() < 1e-9
        && insert.rotation.abs() < 1e-12
        && (insert.x_scale() - 1.0).abs() < 1e-12
        && (insert.y_scale() - 1.0).abs() < 1e-12
        && (insert.z_scale() - 1.0).abs() < 1e-12;
    (!identity).then(|| insert.get_transform())
}

/// Reset a dimension's picture placement to the identity once its subs carry
/// it. Also undoes the transform moving the placement point along with the
/// dimension, which would offset a picture baked in place.
pub fn clear_dim_picture_placement(entity: &mut EntityType) {
    if let EntityType::Dimension(d) = entity {
        let base = d.base_mut();
        if !base.block_name.trim().is_empty() {
            base.insertion_point = Vector3::ZERO;
            base.insertion_rotation = 0.0;
            base.insertion_scale = Vector3::new(1.0, 1.0, 1.0);
        }
    }
}

/// Builds the anonymous `*D` blocks of the dimensions that have none before a
/// drawing is written. The geometry comes from what each dimension draws as,
/// which the renderer computes (arrowhead blocks are flattened through its
/// tessellation), so the renderer registers the baker here and the file code
/// runs it without naming the renderer.
pub struct DimensionBlockBaker(pub fn(&mut Document));

inventory::collect!(DimensionBlockBaker);

/// Runs every registered [`DimensionBlockBaker`] on `doc`. With none
/// registered (a build without the renderer), the blocks stay as they are.
pub fn bake_dimension_blocks(doc: &mut Document) {
    for baker in inventory::iter::<DimensionBlockBaker> {
        (baker.0)(doc);
    }
}
