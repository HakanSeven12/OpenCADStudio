//! Where a block reference puts its block: the transform of each reference
//! and array cell, the blocks an entity draws through, and the definition
//! queries those need.

use document::{Document, EntityType, Handle};
use document::types::Color;
use crate::entities::insert::BlockScalePolicy;
use document::Vector3;
use document::entities::Insert;
use document::types::Matrix3;
use document::types::Matrix4;
use document::types::Transform;

/// Whether a block child uses layer-0 inheritance semantics.
///
/// XREF merge keeps dependent layers distinct by namespacing them as
/// `xref|layer`; its source layer `0` therefore becomes `xref|0` but must still
/// inherit through the containing INSERT exactly like an unprefixed layer 0.
pub fn is_effective_layer_zero(layer_name: &str) -> bool {
    layer_name.eq_ignore_ascii_case("0")
        || layer_name
            .rsplit_once('|')
            .is_some_and(|(_, dependent)| dependent.eq_ignore_ascii_case("0"))
}

pub fn layer_aci(document: &Document, layer: &str) -> u8 {
    document
        .layers
        .get(layer)
        .and_then(|layer| match &layer.color {
            Color::Index(index) => Some(*index),
            _ => None,
        })
        .unwrap_or(0)
}

pub fn block_base_point(document: &Document, block_name: &str) -> Vector3 {
    block_record_by_name(document, block_name)
        .map(|record| {
            document
                .get_entity(record.block_entity_handle)
                .and_then(|entity| match entity {
                    EntityType::Block(block) => Some(block.base_point),
                    _ => None,
                })
                .unwrap_or(record.base_point)
        })
        .unwrap_or(Vector3::ZERO)
}

/// An annotative dimension with a single scale representation has a single
/// picture, its own block: edits drop it and moves carry it like any other
/// dimension's. With several, each scale's block is a separate picture those
/// edits leave behind, so it is drawn from its definition instead.
pub fn single_scale_picture(document: &Document, handle: Handle, block: &str) -> bool {
    crate::entities::annotative::object_scale_memberships(document, handle).len() == 1
        && matches!(
            document.get_entity(handle),
            Some(EntityType::Dimension(stored))
                if stored.base().block_name.trim().eq_ignore_ascii_case(block)
        )
}

/// An unedited dimension whose definition points measure something other than
/// the measurement it stores (group 42) cannot be rebuilt: a dimension copied
/// into a block can keep some points in world coordinates, so one stored as 65
/// rebuilds as 6570. The source application draws the scale's picture, and so
/// do we. Saving refreshes the measurement of every dimension it re-bakes, so
/// a picture an edit left behind is never chosen this way.
pub fn rebuild_disagrees_with_picture(document: &Document, handle: Handle) -> bool {
    let Some(EntityType::Dimension(stored)) = document.get_entity(handle) else {
        return false;
    };
    let measured = stored.stored_measurement();
    let kept = stored.base().actual_measurement;
    !stored.base().block_name.trim().is_empty()
        && (measured - kept).abs() > 1e-6 * measured.abs().max(kept.abs()).max(1.0)
}

/// An annotative dimension's picture drawn at another size than its scale
/// gives: text far from DIMTXT times the scale. Earlier versions of this
/// program saved such pictures at 1:1, and they came back oversized on every
/// open; the dimension is rebuilt instead.
pub fn picture_off_scale(
    document: &Document,
    dimension: &document::entities::Dimension,
    record: &document::tables::BlockRecord,
) -> bool {
    let name = dimension.base().style_name.trim();
    let Some(style) = document.dim_styles.iter().find(|style| {
        style.name.eq_ignore_ascii_case(name)
            || (name.is_empty() && style.name.eq_ignore_ascii_case("Standard"))
    }) else {
        return false;
    };
    let style_annotative = style.annotative;
    let style = crate::entities::dimension::resolved_dimension_style(style, dimension, document);
    // A fixed DIMSCALE, or a non-annotative one (DIMSCALE 0 there follows
    // the viewport), sizes the picture, not the annotation scale.
    if !(style.annotative || style_annotative) || style.dimscale > 1e-6 {
        return false;
    }
    let expected = style.dimtxt
        * crate::entities::annotative::annotative_picture_scale(dimension, document);
    let drawn = record.entity_handles.iter().find_map(|handle| match document.get_entity(*handle) {
        Some(EntityType::Text(text)) => Some(text.height),
        Some(EntityType::MText(text)) => Some(text.height),
        _ => None,
    });
    match drawn {
        Some(drawn) if expected > 0.0 && drawn > 0.0 => !(0.8..=1.25).contains(&(drawn / expected)),
        _ => false,
    }
}

/// A picture drawn away from its own dimension: neither the definition point
/// nor the text position comes near the picture block's drawing. Some
/// converters keep every dimension picture of a view in another frame than
/// the dimension's points, which agree with the rest of the drawing (#5497);
/// the dimension is then drawn from its points. A stored measurement that
/// disagrees with the points is the opposite case, points left in another
/// frame ([`rebuild_disagrees_with_picture`]), and keeps the picture.
/// So does a dimension in plan whose points only have another height than its
/// picture: seen from above, the picture is in its place (#6423).
pub fn picture_away_from_definition(
    document: &Document,
    dimension: &document::entities::Dimension,
    picture: &Insert,
) -> bool {
    let base = dimension.base();
    if base.actual_measurement >= 0.0
        && rebuild_disagrees_with_picture(document, base.common.handle)
    {
        return false;
    }
    let text = Matrix3::arbitrary_axis(base.normal) * base.text_middle_point;
    let in_plan = base.normal.x.abs() < 1e-9 && base.normal.y.abs() < 1e-9;
    let near = |bounds: document::types::BoundingBox3D| {
        let margin = (bounds.max - bounds.min).length() * 0.25 + 1e-6;
        [base.definition_point, text].into_iter().any(|p| {
            p.x >= bounds.min.x - margin
                && p.x <= bounds.max.x + margin
                && p.y >= bounds.min.y - margin
                && p.y <= bounds.max.y + margin
                && (in_plan
                    || (p.z >= bounds.min.z - margin && p.z <= bounds.max.z + margin))
        })
    };
    // A point near the picture's lines is near the whole picture. Laying out
    // its text to measure it is slow, and this runs for every dimension each
    // time the drawing's block references are collected.
    if crate::entities::bounds::insert_line_bounds(document, picture).is_some_and(near) {
        return false;
    }
    crate::entities::bounds::insert_world_bounds(document, picture)
        .is_some_and(|bounds| !near(bounds))
}

/// The block reference that places a dimension's picture block: at the
/// dimension's insertion point, with its insertion rotation and scale. The
/// point is stored in the dimension's OCS; the picture's sub-entities are in
/// world coordinates, so only the point goes through the OCS. A zero scale
/// component (an unread field) counts as 1 rather than collapsing the picture.
pub fn dimension_picture_insert(
    base: &document::entities::dimension::DimensionBase,
    block_name: String,
) -> Insert {
    let scale = |s: f64| if s.abs() < 1e-12 { 1.0 } else { s };
    let point = Matrix3::arbitrary_axis(base.normal) * base.insertion_point;
    Insert::new(block_name, point)
        .with_scale(
            scale(base.insertion_scale.x),
            scale(base.insertion_scale.y),
            scale(base.insertion_scale.z),
        )
        .with_rotation(base.insertion_rotation)
}

pub fn insert_transform(document: &Document, insert: &Insert) -> Transform {
    insert_transform_with_base(insert, block_base_point(document, &insert.block_name))
}

/// [`insert_transform`] for a caller that already resolved the block's base
/// point (the `-INSERT` command builds the INSERT before the drawing is in
/// scope), so the base-point convention lives in exactly one place:
/// world = insert_point + Rot(rotation) * Scale * (P - base).
pub fn insert_transform_with_base(insert: &Insert, base: Vector3) -> Transform {
    Transform::from_translation(Vector3::new(-base.x, -base.y, -base.z))
        .then(&insert.get_transform())
}

/// A transform as a matrix. Its axes are the transform's own. Read off as the
/// difference of two transformed points instead, a millimetre block placed
/// from millions of metres away loses digits, and lands about a metre off.
pub fn transform_matrix(transform: &Transform) -> glam::DMat4 {
    glam::DMat4::from_cols_array_2d(&transform.matrix.m).transpose()
}

/// [`insert_transform`] as a matrix: block coordinates to the coordinates the
/// reference is drawn in.
pub fn insert_matrix(document: &Document, insert: &Insert) -> glam::DMat4 {
    transform_matrix(&insert_transform(document, insert))
}

pub fn insert_transform_with_policy(
    document: &Document,
    insert: &Insert,
    annotation_scale: f32,
    scale_policy: BlockScalePolicy,
) -> Transform {
    let mut transform = insert_transform(document, insert);
    if scale_policy == BlockScalePolicy::FromInsert
        && (annotation_scale - 1.0).abs() > 1.0e-6
        && insert
            .common
            .extended_data
            .get_record("AcAnnotativeData")
            .is_some()
    {
        let point = insert.insert_point;
        let scale = Transform::from_translation(Vector3::new(-point.x, -point.y, -point.z))
            .then(&Transform::from_scale(annotation_scale as f64))
            .then(&Transform::from_translation(Vector3::new(
                point.x, point.y, point.z,
            )));
        transform = transform.then(&scale);
    }
    transform
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum BlockRole {
    Insert,
    DimensionPicture,
    TablePicture,
    TableCell,
    MultiLeaderContent,
    /// The view from above of a multi-view block reference.
    PlanView,
    LineStyleSymbol,
    ArrowHead,
}

#[derive(Clone)]
pub struct BlockUse {
    pub block: Handle,
    pub insert: Insert,
    pub role: BlockRole,
    pub scale_policy: BlockScalePolicy,
    /// Whether this edge belongs to the active render representation. Inactive
    /// edges remain dependencies so cache invalidation and purge stay complete.
    pub active: bool,
    pub replaces_host_wire: bool,
    pub suppress_root_points: bool,
}

pub fn block_record_by_name<'a>(
    document: &'a Document,
    name: &str,
) -> Option<&'a document::tables::BlockRecord> {
    document.block_records.get(name).or_else(|| {
        document
            .block_records
            .iter()
            .find(|record| record.name.eq_ignore_ascii_case(name))
    })
}

pub fn block_use(
    document: &Document,
    mut insert: Insert,
    role: BlockRole,
    scale_policy: BlockScalePolicy,
    active: bool,
    replaces_host_wire: bool,
    suppress_root_points: bool,
) -> BlockUse {
    let block = block_record_by_name(document, &insert.block_name).map_or(Handle::NULL, |record| {
        insert.block_name.clone_from(&record.name);
        record.handle
    });
    BlockUse {
        block,
        insert,
        role,
        scale_policy,
        active,
        replaces_host_wire,
        suppress_root_points,
    }
}

/// Every direct block edge owned by an entity. One host may have multiple
/// edges, such as block-valued table cells. Representation flags let renderers
/// choose the active picture while dependency consumers keep the full graph.
pub fn entity_owned_block_uses(
    document: &Document,
    entity: &EntityType,
    annotation_scale: f32,
) -> Vec<BlockUse> {
    match entity {
        EntityType::Insert(insert) => vec![block_use(
            document,
            insert.as_ref().clone(),
            BlockRole::Insert,
            BlockScalePolicy::FromInsert,
            true,
            true,
            false,
        )],
        EntityType::Dimension(dimension) => {
            let name = dimension.base().block_name.trim();
            if let Some(record) = block_record_by_name(document, name)
                .filter(|record| !record.entity_handles.is_empty())
            {
                let base = dimension.base();
                let mut insert = dimension_picture_insert(base, record.name.clone());
                insert.common = base.common.clone();
                let picture = (!crate::entities::annotative::is_annotative(document, entity)
                    || single_scale_picture(document, base.common.handle, &record.name)
                    || rebuild_disagrees_with_picture(document, base.common.handle))
                    && !picture_off_scale(document, dimension, record)
                    && !picture_away_from_definition(document, dimension, &insert);
                vec![block_use(
                    document,
                    insert,
                    BlockRole::DimensionPicture,
                    BlockScalePolicy::FromInsert,
                    picture,
                    picture,
                    true,
                )]
            } else {
                Vec::new()
            }
        }
        EntityType::Table(table) => {
            let picture_record = table.block_record_handle.and_then(|handle| {
                document
                    .block_records
                    .iter()
                    .find(|record| record.handle == handle)
                    .filter(|record| !record.entity_handles.is_empty())
            });
            let mut uses = Vec::new();
            if let Some(record) = picture_record {
                // The picture block holds the table already turned to its
                // horizontal direction (texts, grid and fills), relative to the
                // insertion point: it is drawn there with no rotation of its own.
                let mut insert = Insert::new(record.name.clone(), table.insertion_point);
                insert.common = table.common.clone();
                uses.push(block_use(
                    document,
                    insert,
                    BlockRole::TablePicture,
                    BlockScalePolicy::FromInsert,
                    true,
                    true,
                    false,
                ));
            }
            let cells_active = picture_record.is_none();
            uses.extend(
                crate::entities::table::block_cell_inserts(table, document, annotation_scale)
                    .into_iter()
                    .map(|insert| {
                        block_use(
                            document,
                            insert,
                            BlockRole::TableCell,
                            BlockScalePolicy::Applied,
                            cells_active,
                            false,
                            false,
                        )
                    }),
            );
            uses
        }
        EntityType::MultiLeader(multileader) => {
            crate::entities::multileader::block_content_insert(document, multileader)
                .map(|insert| {
                    vec![block_use(
                        document,
                        insert,
                        BlockRole::MultiLeaderContent,
                        BlockScalePolicy::Applied,
                        true,
                        false,
                        false,
                    )]
                })
                .unwrap_or_default()
        }
        EntityType::Extended(_) => crate::entities::arch::shown_blocks(entity, document)
            .into_iter()
            .map(|insert| {
                block_use(
                    document,
                    insert,
                    BlockRole::PlanView,
                    BlockScalePolicy::Applied,
                    true,
                    true,
                    false,
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn entity_render_block_uses(
    document: &Document,
    entity: &EntityType,
    annotation_scale: f32,
) -> Vec<BlockUse> {
    entity_owned_block_uses(document, entity, annotation_scale)
}

pub const MAX_MINSERT_INSTANCES: usize = 20_000;

pub fn array_offsets(insert: &Insert) -> Vec<[f64; 3]> {
    if !insert.is_minsert() {
        return vec![[0.0; 3]];
    }
    let instance_count = insert.instance_count();
    if instance_count > MAX_MINSERT_INSTANCES {
        eprintln!(
            "MINSERT '{}' requests {} instances ({}x{}), exceeding the {} budget; rendering a single instance instead",
            insert.block_name,
            instance_count,
            insert.row_count,
            insert.column_count,
            MAX_MINSERT_INSTANCES
        );
        return vec![[0.0; 3]];
    }
    let mut offsets = Vec::with_capacity(instance_count);
    for row in 0..insert.row_count {
        for column in 0..insert.column_count {
            offsets.push([
                column as f64 * insert.column_spacing,
                row as f64 * insert.row_spacing,
                0.0,
            ]);
        }
    }
    offsets
}

pub fn insert_instance_transform(
    document: &Document,
    insert: &Insert,
    offset: [f64; 3],
    annotation_scale: f32,
    scale_policy: BlockScalePolicy,
) -> Transform {
    let transform = insert_transform_with_policy(document, insert, annotation_scale, scale_policy);
    if offset == [0.0; 3] {
        transform
    } else {
        let orientation = Transform::from_matrix(Matrix4::rotation_z(insert.rotation)).then(
            &Transform::from_matrix(Matrix4::from_matrix3(Matrix3::arbitrary_axis(
                insert.normal,
            ))),
        );
        let world_offset =
            orientation.apply_rotation(Vector3::new(offset[0], offset[1], offset[2]));
        transform.then(&Transform::from_translation(world_offset))
    }
}

pub fn insert_instance_translation_delta(
    document: &Document,
    insert: &Insert,
    offset: [f64; 3],
    annotation_scale: f32,
    scale_policy: BlockScalePolicy,
) -> Vector3 {
    let base =
        insert_instance_transform(document, insert, [0.0; 3], annotation_scale, scale_policy)
            .apply(Vector3::ZERO);
    let instance =
        insert_instance_transform(document, insert, offset, annotation_scale, scale_policy)
            .apply(Vector3::ZERO);
    instance - base
}

pub fn block_contains_hatch(
    document: &Document,
    block_name: &str,
    memo: &mut std::collections::HashMap<String, bool>,
) -> bool {
    block_contains_kind(document, block_name, memo, &|entity| {
        matches!(entity, EntityType::Hatch(_))
    })
}

/// Whether the block, or a block it nests, holds an entity `is_kind` accepts.
pub fn block_contains_kind(
    document: &Document,
    block_name: &str,
    memo: &mut std::collections::HashMap<String, bool>,
    is_kind: &dyn Fn(&EntityType) -> bool,
) -> bool {
    let key = block_name.to_ascii_lowercase();
    if let Some(&contains) = memo.get(&key) {
        return contains;
    }
    memo.insert(key.clone(), false);
    let contains = block_record_by_name(document, block_name).is_some_and(|record| {
        record
            .entity_handles
            .iter()
            .any(|&handle| match document.get_entity(handle) {
                Some(entity) if is_kind(entity) => true,
                Some(entity) => entity_render_block_uses(document, entity, 1.0)
                    .into_iter()
                    .filter(|block_use| block_use.active)
                    .any(|block_use| {
                        block_contains_kind(document, &block_use.insert.block_name, memo, is_kind)
                    }),
                _ => false,
            })
    });
    memo.insert(key, contains);
    contains
}

impl BlockUse {
    pub fn covers(&self, target: Handle, stored: &str) -> bool {
        (!self.block.is_null() && self.block == target)
            || self.insert.block_name.eq_ignore_ascii_case(stored)
    }
}

/// Move the terminator of every definition that grew in place. A path that
/// appends entities into an existing definition — a reloaded external
/// reference, a rebuilt representation — can leave the ENDBLK below them;
/// records already terminated after their body are not touched. Model and
/// paper space are laid out by the document layer and stay as they are.
pub fn normalize_block_terminators(document: &mut document::Document) {
    let model_space = document.header.model_space_block_handle;
    let paper_space = document.header.paper_space_block_handle;
    let names: Vec<String> = document
        .block_records
        .iter()
        .filter(|record| record.handle != model_space && record.handle != paper_space)
        .filter(|record| {
            let end = record.block_end_handle;
            let last_body = record
                .entity_handles
                .iter()
                .map(|handle| handle.value())
                .max()
                .unwrap_or(0);
            !end.is_null()
                && (end.value() <= last_body
                    || !matches!(document.get_entity(end), Some(EntityType::BlockEnd(_))))
        })
        .map(|record| record.name.clone())
        .collect();
    for name in names {
        let Some(br_handle) = document.block_records.get(&name).map(|br| br.handle) else {
            continue;
        };
        let stale = document
            .block_records
            .get(&name)
            .map(|br| br.block_end_handle)
            .filter(|handle| {
                matches!(
                    document.get_entity(*handle),
                    Some(EntityType::BlockEnd(block))
                        if block.common.owner_handle.is_null()
                            || block.common.owner_handle == br_handle
                )
            });
        let end_handle = document.allocate_handle();
        let mut block_end = document::entities::BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = br_handle;
        if document
            .add_entity(EntityType::BlockEnd(block_end))
            .is_err()
        {
            continue;
        }
        if let Some(stale) = stale {
            document.remove_entity(stale);
        }
        if let Some(record) = document.block_records.get_mut(&name) {
            record.block_end_handle = end_handle;
        }
    }
}

#[cfg(test)]
mod matrix_tests {
    use super::*;

    /// A millimetre block with coordinates in the billions, turned about the
    /// drawing's origin and moved back: the matrix takes its points where the
    /// transform does, to a hundredth of a millimetre.
    #[test]
    fn the_matrix_of_a_far_reference_takes_points_where_its_transform_does() {
        let document = Document::new();
        for degrees in [0.0_f64, 45.0, 90.0, 137.0, -17.5] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let at = Vector3::new(
                500_000.0 - (cos * 500_000.0 - sin * 6_900_000.0),
                6_900_000.0 - (sin * 500_000.0 + cos * 6_900_000.0),
                5.0,
            );
            let insert = Insert::new("Far", at)
                .with_scale(0.001, 0.001, 0.001)
                .with_rotation(degrees.to_radians());
            let matrix = insert_matrix(&document, &insert);
            for p in [
                Vector3::ZERO,
                Vector3::new(500_000_000.0, 6_900_000_000.0, 20_000.0),
                Vector3::new(500_012_000.0, 6_900_080_000.0, 18_000.0),
            ] {
                let want = insert_transform(&document, &insert).apply(p);
                let got = matrix.transform_point3(glam::DVec3::new(p.x, p.y, p.z));
                let off = (got - glam::DVec3::new(want.x, want.y, want.z)).length();
                assert!(off < 1e-5, "turned {degrees}: {off} m off at {p:?}");
            }
        }
    }
}
