//! Associative arrays as the drawing stores them: an AcDbAssocAction whose
//! body is an AcDbAssocArrayActionBody, with dependencies on the array INSERT
//! (read + write), the anonymous block holding the item INSERTs (write) and the
//! anonymous block holding the source objects (read). The action's value
//! parameters (Items, ItemSpacing, Rows, …) define where the items go.

use document::objects::{
    AssocAction, AssocArrayActionBody, AssocDependency, AssocEvalValue, AssocValueParam,
    AssociativeData, ObjectType,
};
use document::EntityType;
use document::{Document, Handle};
use glam::{DMat4, DVec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrayKind {
    Rectangular,
    Polar,
    Path,
}

/// One associative array, resolved from its array INSERT.
#[derive(Clone, Debug)]
pub struct AssocArray {
    pub insert: Handle,
    pub action: Handle,
    pub body: Handle,
    /// Block record holding the item INSERTs.
    pub array_block: Handle,
    /// Block record holding the source objects.
    pub source_block: Handle,
    pub kind: ArrayKind,
}

fn dependency(document: &Document, handle: Handle) -> Option<&AssocDependency> {
    match document.objects.get(&handle)? {
        ObjectType::Associative(object) => match &object.data {
            AssociativeData::Dependency(dependency) => Some(dependency),
            AssociativeData::GeomDependency(geom) => Some(&geom.dependency),
            AssociativeData::ValueDependency(value) => Some(&value.dependency),
            _ => None,
        },
        _ => None,
    }
}

pub fn action(document: &Document, handle: Handle) -> Option<&AssocAction> {
    match document.objects.get(&handle)? {
        ObjectType::Associative(object) => match &object.data {
            AssociativeData::Action(action) => Some(action),
            _ => None,
        },
        _ => None,
    }
}

pub fn body(document: &Document, handle: Handle) -> Option<&AssocArrayActionBody> {
    match document.objects.get(&handle)? {
        ObjectType::Associative(object) => match &object.data {
            AssociativeData::ArrayActionBody(body) => Some(body),
            AssociativeData::ArrayModifyActionBody(modify) => Some(&modify.body),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `handle` is the record that lists the replaced items of an array.
/// The items it lists name it as their second handle.
fn is_modify_body(document: &Document, handle: Handle) -> bool {
    matches!(document.objects.get(&handle), Some(ObjectType::Associative(object))
        if matches!(object.data, AssociativeData::ArrayModifyActionBody(_)))
}

/// The associative array whose array INSERT is `insert`, if any.
pub fn array_of_insert(document: &Document, insert: Handle) -> Option<AssocArray> {
    document.objects.iter().find_map(|(&handle, object)| {
        let ObjectType::Associative(object) = object else {
            return None;
        };
        let AssociativeData::Action(action) = &object.data else {
            return None;
        };
        let array_body = body(document, action.action_body)?;
        let (mut array_block, mut source_block, mut owns_insert) =
            (Handle::NULL, Handle::NULL, false);
        for link in &action.dependencies {
            let Some(dependency) = dependency(document, link.dependency) else {
                continue;
            };
            match (
                dependency.is_read_dependency,
                dependency.is_write_dependency,
            ) {
                (true, true) if dependency.dependent_on == insert => owns_insert = true,
                (false, true) => array_block = dependency.dependent_on,
                // A path array also reads its path; the source is the block.
                (true, false)
                    if source_block.is_null()
                        && document
                            .block_records
                            .iter()
                            .any(|record| record.handle == dependency.dependent_on) =>
                {
                    source_block = dependency.dependent_on
                }
                _ => {}
            }
        }
        let kind = match array_body.parameter_block.as_str() {
            "AcDbAssocArrayRectangularParameters" => ArrayKind::Rectangular,
            "AcDbAssocArrayPolarParameters" => ArrayKind::Polar,
            "AcDbAssocArrayPathParameters" => ArrayKind::Path,
            _ => return None,
        };
        (owns_insert && !array_block.is_null() && !source_block.is_null()).then_some(AssocArray {
            insert,
            action: handle,
            body: action.action_body,
            array_block,
            source_block,
            kind,
        })
    })
}

/// An array action whose array INSERT is gone (erased or exploded): it has
/// nothing left to drive and is dropped when the networks are written. So is
/// the action that lists replaced items once no item of a live array names it.
pub fn orphaned_array_action(document: &Document, handle: Handle) -> bool {
    let Some(action) = action(document, handle) else {
        return false;
    };
    if body(document, action.action_body).is_none() {
        return false;
    }
    if is_modify_body(document, action.action_body) {
        return !document.objects.values().any(|object| {
            matches!(object, ObjectType::Associative(object)
                if matches!(&object.data, AssociativeData::ArrayActionBody(body)
                    if body.items.iter().any(|item| item.second_handle == Some(action.action_body))
                        && !orphaned_array_action(document, object.owner)))
        });
    }
    !action.dependencies.iter().any(|link| {
        dependency(document, link.dependency).is_some_and(|dependency| {
            dependency.is_read_dependency
                && dependency.is_write_dependency
                && document.get_entity(dependency.dependent_on).is_some()
        })
    })
}

/// The value parameters of an array action: inline in the action (R2013+)
/// or in the body's parameter section (R2007).
pub fn value_params<'a>(document: &'a Document, array: &AssocArray) -> &'a [AssocValueParam] {
    match action(document, array.action) {
        Some(action) if !action.values.is_empty() => &action.values,
        _ => body(document, array.body).map_or(&[], |body| &body.parameter_body.values),
    }
}

/// The number a value parameter holds, whatever its stored type.
pub fn param_value(params: &[AssocValueParam], name: &str) -> Option<f64> {
    let param = params.iter().find(|param| param.name == name)?;
    match &param.variables.first()?.value.value {
        AssocEvalValue::Real(value) => Some(*value),
        AssocEvalValue::Long(value) => Some(f64::from(*value)),
        AssocEvalValue::Short(value) => Some(f64::from(*value)),
        AssocEvalValue::Byte(value) => Some(f64::from(*value)),
        _ => None,
    }
}

/// Store `value` in a value parameter, keeping its stored type.
pub fn set_param_value(params: &mut [AssocValueParam], name: &str, value: f64) -> bool {
    let Some(variable) = params
        .iter_mut()
        .find(|param| param.name == name)
        .and_then(|param| param.variables.first_mut())
    else {
        return false;
    };
    variable.value.value = match variable.value.value {
        AssocEvalValue::Long(_) => AssocEvalValue::Long(value.round() as i32),
        AssocEvalValue::Short(_) => AssocEvalValue::Short(value.round() as i16),
        AssocEvalValue::Byte(_) => AssocEvalValue::Byte(value.round() as u8),
        _ => AssocEvalValue::Real(value),
    };
    true
}

/// The direction columns step along: the line of the action's "RowProfile"
/// parameter, X when the array has none.
pub fn column_axis(document: &Document, array: &AssocArray) -> DVec3 {
    let Some(action) = action(document, array.action) else {
        return DVec3::X;
    };
    action
        .owned_parameters
        .iter()
        .find_map(|handle| {
            let ObjectType::Associative(object) = document.objects.get(handle)? else {
                return None;
            };
            let AssociativeData::EdgeActionParam(edge) = &object.data else {
                return None;
            };
            if edge.single_dependency.action_param.name != "RowProfile" || edge.action_type != 19 {
                return None;
            }
            match edge.curve.get(1)? {
                document::objects::AssocCurveValue::Point(direction) => {
                    DVec3::new(direction.x, direction.y, direction.z).try_normalize()
                }
                _ => None,
            }
        })
        .unwrap_or(DVec3::X)
}

/// The plane normal of an array: its "BaseNormal" vertex parameter, Z when
/// the array has none.
pub fn base_normal(document: &Document, array: &AssocArray) -> DVec3 {
    let Some(action) = action(document, array.action) else {
        return DVec3::Z;
    };
    action
        .owned_parameters
        .iter()
        .find_map(|handle| {
            let ObjectType::Associative(object) = document.objects.get(handle)? else {
                return None;
            };
            let AssociativeData::VertexActionParam(vertex) = &object.data else {
                return None;
            };
            if vertex.single_dependency.action_param.name != "BaseNormal" {
                return None;
            }
            DVec3::new(vertex.point.x, vertex.point.y, vertex.point.z).try_normalize()
        })
        .unwrap_or(DVec3::Z)
}

/// Item placements of a rectangular array in array-local coordinates:
/// (column, row, level) and the offset of the item's base point. Columns
/// step along `axis`; rows run at AxesAngle from it about `normal`, and
/// levels along `normal`. The items are listed column by column, each row
/// of it and each level of that: AutoCAD writes them so, and loses the
/// replaced items of a list in another order when a count changes (#6467).
pub fn rectangular_items(
    params: &[AssocValueParam],
    axis: DVec3,
    normal: DVec3,
) -> Vec<([i32; 3], DVec3)> {
    let get = |name: &str, default: f64| param_value(params, name).unwrap_or(default);
    let (columns, rows, levels) = (
        get("Items", 1.0).max(1.0) as i32,
        get("Rows", 1.0).max(1.0) as i32,
        get("Levels", 1.0).max(1.0) as i32,
    );
    let column_step = axis * get("ItemSpacing", 0.0);
    let axes = get("AxesAngle", std::f64::consts::FRAC_PI_2);
    let row_axis = glam::DQuat::from_axis_angle(normal, axes) * axis;
    let row_step = row_axis * get("RowSpacing", 0.0) + normal * get("RowElevation", 0.0);
    let level_step = normal * get("LevelSpacing", 0.0);
    let mut items = Vec::with_capacity((columns * rows * levels).max(0) as usize);
    for column in 0..columns {
        for row in 0..rows {
            for level in 0..levels {
                let offset = column_step * f64::from(column)
                    + row_step * f64::from(row)
                    + level_step * f64::from(level);
                items.push(([column, row, level], offset));
            }
        }
    }
    items
}

/// An array item's placement in array-local coordinates, as stored.
pub fn stored_item_transform(item: &document::objects::AssocArrayItem) -> DMat4 {
    if item.uses_default_transform {
        let offset = item.x_direction;
        DMat4::from_translation(DVec3::new(offset.x, offset.y, offset.z))
    } else {
        DMat4::from_cols_array(&item.transform).transpose()
    }
}

/// The in-plane X axis angles are measured from: world X for a plan array,
/// the arbitrary-axis direction otherwise.
fn plane_x(normal: DVec3) -> DVec3 {
    if normal.x.abs() < 1.0 / 64.0 && normal.y.abs() < 1.0 / 64.0 {
        DVec3::Y.cross(normal).normalize()
    } else {
        DVec3::Z.cross(normal).normalize()
    }
}

/// The centre of a polar array, recovered from its first item and its
/// Radius and StartAngle.
pub fn polar_center(document: &Document, array: &AssocArray) -> Option<DVec3> {
    let params = value_params(document, array);
    let first = body(document, array.body)?
        .items
        .iter()
        .find(|item| item.location == [0, 0, 0])?;
    let normal = base_normal(document, array);
    let x = plane_x(normal);
    let y = normal.cross(x);
    let start = param_value(params, "StartAngle").unwrap_or(0.0);
    let radius = param_value(params, "Radius")?;
    Some(
        stored_item_transform(first).w_axis.truncate()
            - (x * start.cos() + y * start.sin()) * radius,
    )
}

/// Item placements of a polar array about `center`: each item turns about
/// the centre by its multiple of ItemSpacing (rotated with it unless
/// AlignItems is 0); rows step the radius out, levels step along the normal.
/// Listed item by item, as [`rectangular_items`] lists its columns.
pub fn polar_items(
    params: &[AssocValueParam],
    center: DVec3,
    normal: DVec3,
) -> Vec<([i32; 3], DMat4)> {
    let get = |name: &str, default: f64| param_value(params, name).unwrap_or(default);
    let (count, rows, levels) = (
        get("Items", 1.0).max(1.0) as i32,
        get("Rows", 1.0).max(1.0) as i32,
        get("Levels", 1.0).max(1.0) as i32,
    );
    // ponytail: Direction 0 read as clockwise; no sample with 0 to confirm.
    let sign = if get("Direction", 1.0) == 0.0 {
        -1.0
    } else {
        1.0
    };
    let align = get("AlignItems", 1.0) != 0.0;
    let (spacing, start, radius) = (
        get("ItemSpacing", 0.0),
        get("StartAngle", 0.0),
        get("Radius", 0.0),
    );
    let x = plane_x(normal);
    let y = normal.cross(x);
    let start_dir = x * start.cos() + y * start.sin();
    let mut items = Vec::with_capacity((count * rows * levels).max(0) as usize);
    for item in 0..count {
        let turn = glam::DQuat::from_axis_angle(normal, sign * f64::from(item) * spacing);
        for row in 0..rows {
            let ring = radius + f64::from(row) * get("RowSpacing", 0.0);
            for level in 0..levels {
                let lift = normal
                    * (f64::from(row) * get("RowElevation", 0.0)
                        + f64::from(level) * get("LevelSpacing", 0.0));
                let position = center + turn * (start_dir * ring) + lift;
                let placement = if align {
                    DMat4::from_rotation_translation(turn, position)
                } else {
                    DMat4::from_translation(position)
                };
                items.push(([item, row, level], placement));
            }
        }
    }
    items
}

/// The curve a path array follows: what its read dependency on a drawing
/// object (not the source block) watches.
pub fn path_entity(document: &Document, array: &AssocArray) -> Option<(Handle, EntityType)> {
    action(document, array.action)?
        .dependencies
        .iter()
        .find_map(|link| {
            let dependency = dependency(document, link.dependency)?;
            if !dependency.is_read_dependency
                || dependency.is_write_dependency
                || dependency.dependent_on == array.source_block
            {
                return None;
            }
            let entity = document.get_entity(dependency.dependent_on)?;
            Some((dependency.dependent_on, entity.clone()))
        })
}

/// World to array-block coordinates: the inverse of the array reference's
/// transform (identity when the reference is missing).
fn array_block_from_world(document: &Document, insert: Handle) -> DMat4 {
    let Some(EntityType::Insert(reference)) = document.get_entity(insert) else {
        return DMat4::IDENTITY;
    };
    crate::scene::render_graph::insert_matrix(document, reference).inverse()
}

/// Path positions and XY travel directions shared by ARRAYPATH previews,
/// independent copies and associative arrays. A fixed spacing means Measure.
/// Divide includes both ends of an open path and visits a closed seam once.
pub fn path_stations(
    curve: &ocs_geom::space::PlanarCurve,
    count: u32,
    spacing: Option<f64>,
    reversed: bool,
) -> impl Iterator<Item = (DVec3, glam::DVec2)> + Clone + '_ {
    let length = curve.length();
    let intervals = if curve.is_closed() { count } else { count.saturating_sub(1) };
    let spacing = spacing.unwrap_or_else(|| length / f64::from(intervals.max(1)));
    (0..count).map(move |item| {
        let along = (spacing * f64::from(item)).min(length);
        let distance = if reversed { length - along } else { along };
        let t = curve.parameter_at_distance(distance);
        let point = DVec3::from_array(curve.point_at(t));
        // Differencing nearby world points loses direction on small survey
        // geometry. Use the derivative, averaging both sides at a corner.
        let direction = |u| DVec3::from_array(curve.tangent_at(u)).truncate().normalize_or_zero();
        let tangent = if matches!(curve.curve, ocs_geom::geom2d::Curve::Polyline(_))
            && t > 0.0 && t < 1.0
        {
            direction((t - 1e-10).max(0.0)) + direction((t + 1e-10).min(1.0))
        } else {
            direction(t)
        };
        let tangent = tangent.try_normalize().unwrap_or_else(|| {
            let step = (length * 1e-6).max(1e-9);
            let at = |d: f64| DVec3::from_array(curve.point_at_distance(d.clamp(0.0, length)));
            (at(distance + step) - at(distance - step))
                .truncate()
                .try_normalize()
                .unwrap_or(glam::DVec2::X)
        });
        (point, if reversed { -tangent } else { tangent })
    })
}

/// The items of a path array along `path`: `Items` of them `ItemSpacing`
/// apart from the path's start (its end when `PathDirection` is 0), spread
/// over the whole path when `Method` is 0 (Divide), turned to the travel
/// direction when `AlignItems` is set. Rows step to the left of the path
/// and levels up. Listed item by item, as [`rectangular_items`] lists its
/// columns.
pub fn path_items(params: &[AssocValueParam], path: &EntityType) -> Vec<([i32; 3], DMat4)> {
    let get = |name: &str, default: f64| param_value(params, name).unwrap_or(default);
    let Some(curve) = crate::entities::curve::entity_curve(path) else {
        return Vec::new();
    };
    let length = curve.length();
    if !length.is_finite() || length <= 0.0 {
        return Vec::new();
    }
    let count = get("Items", 1.0).clamp(1.0, 100_000.0) as i32;
    let (rows, levels) = (
        get("Rows", 1.0).clamp(1.0, 1000.0) as i32,
        get("Levels", 1.0).clamp(1.0, 1000.0) as i32,
    );
    let divide = param_value(params, "Method") == Some(0.0);
    let spacing = (!divide).then(|| get("ItemSpacing", 0.0));
    let reversed = get("PathDirection", 1.0) == 0.0;
    let align = get("AlignItems", 1.0) != 0.0;
    let stations = path_stations(&curve, count as u32, spacing, reversed);
    let mut items = Vec::with_capacity((count * rows * levels).max(0) as usize);
    for (item, (point, tangent)) in stations.enumerate() {
        for row in 0..rows {
            for level in 0..levels {
                let left = DVec3::new(-tangent.y, tangent.x, 0.0);
                let position = point
                    + left * (f64::from(row) * get("RowSpacing", 0.0))
                    + DVec3::Z
                        * (f64::from(row) * get("RowElevation", 0.0)
                            + f64::from(level) * get("LevelSpacing", 0.0));
                let placement = if align {
                    DMat4::from_rotation_translation(
                        glam::DQuat::from_rotation_z(tangent.y.atan2(tangent.x)),
                        position,
                    )
                } else {
                    DMat4::from_translation(position)
                };
                items.push(([item as i32, row, level], placement));
            }
        }
    }
    items
}

/// The rows the Properties palette shows for an array: (field, parameter,
/// label, kind) where kind 0 is a count, 1 a length and 2 an angle.
fn property_rows(kind: ArrayKind) -> &'static [(&'static str, &'static str, &'static str, u8)] {
    match kind {
        ArrayKind::Rectangular => &[
            ("assoc_array_columns", "Items", "Columns", 0),
            (
                "assoc_array_column_spacing",
                "ItemSpacing",
                "Column spacing",
                1,
            ),
            ("assoc_array_rows", "Rows", "Rows", 0),
            ("assoc_array_row_spacing", "RowSpacing", "Row spacing", 1),
            ("assoc_array_levels", "Levels", "Levels", 0),
            (
                "assoc_array_level_spacing",
                "LevelSpacing",
                "Level spacing",
                1,
            ),
        ],
        ArrayKind::Polar => &[
            ("assoc_array_items", "Items", "Items", 0),
            ("assoc_array_fill_angle", "FillAngle", "Fill angle", 2),
            ("assoc_array_radius", "Radius", "Radius", 1),
            ("assoc_array_rows", "Rows", "Rows", 0),
            ("assoc_array_row_spacing", "RowSpacing", "Row spacing", 1),
            ("assoc_array_levels", "Levels", "Levels", 0),
            (
                "assoc_array_level_spacing",
                "LevelSpacing",
                "Level spacing",
                1,
            ),
        ],
        ArrayKind::Path => &[
            ("assoc_array_items", "Items", "Items", 0),
            ("assoc_array_item_spacing", "ItemSpacing", "Item spacing", 1),
            ("assoc_array_rows", "Rows", "Rows", 0),
            ("assoc_array_row_spacing", "RowSpacing", "Row spacing", 1),
            ("assoc_array_levels", "Levels", "Levels", 0),
            (
                "assoc_array_level_spacing",
                "LevelSpacing",
                "Level spacing",
                1,
            ),
        ],
    }
}

/// The Properties section of an associative array.
pub fn property_section(
    document: &Document,
    array: &AssocArray,
) -> crate::scene::model::object::PropSection {
    use crate::entities::common::{format_angle, format_length};
    use crate::scene::model::object::{PropSection, PropValue, Property};
    let params = value_params(document, array);
    // A path array whose path is gone keeps its items as they are.
    let fixed = array.kind == ArrayKind::Path && path_entity(document, array).is_none();
    let props = property_rows(array.kind)
        .iter()
        .filter_map(|&(field, name, label, kind)| {
            let value = param_value(params, name)?;
            let text = match kind {
                0 => format!("{}", value.round() as i64),
                1 => format_length(value),
                _ => format_angle(value),
            };
            Some(Property {
                label: crate::t!(label).into_owned(),
                field,
                value: if fixed {
                    PropValue::ReadOnly(text)
                } else {
                    PropValue::EditText(text)
                },
            })
        })
        .collect();
    let title = match array.kind {
        ArrayKind::Rectangular => "Array (Rectangular)",
        ArrayKind::Polar => "Array (Polar)",
        ArrayKind::Path => "Array (Path)",
    };
    PropSection {
        title: crate::t!(title).into_owned(),
        props,
    }
}

/// Write a Properties edit of an array row: the parameter changes and the
/// items are placed again. `text` is the typed value (counts, lengths in
/// drawing units, angles as typed angles).
pub fn apply_field(
    scene: &mut crate::scene::Scene,
    array: &AssocArray,
    field: &str,
    text: &str,
) -> Result<(), String> {
    let Some(&(_, name, _, kind)) = property_rows(array.kind).iter().find(|row| row.0 == field)
    else {
        return Err("unknown array field".into());
    };
    let value = match kind {
        0 => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| *v >= 1.0 && *v <= 100_000.0)
            .map(f64::round),
        1 => crate::entities::common::parse_typed_length(text),
        _ => crate::entities::common::parse_typed_angle(text),
    }
    .filter(|v| v.is_finite())
    .ok_or("invalid value")?;
    update(scene, array, &[(name, value)])
}

/// Change an array's parameters and place its items again: the item
/// INSERTs in the array block, the body's item records and the parameter
/// values move together, so the array stays associative on save.
pub fn update(
    scene: &mut crate::scene::Scene,
    array: &AssocArray,
    changes: &[(&str, f64)],
) -> Result<(), String> {
    rebuild(scene, array, changes, false, DVec3::ZERO)
}

/// The body's record of an item placed again, with the edits it keeps. An
/// erased item has no reference (`first_handle`).
fn edited_array_item(
    location: [i32; 3],
    placement: &DMat4,
    edit_flags: i32,
    relative: Option<[f64; 16]>,
    first_handle: Option<Handle>,
    second_handle: Option<Handle>,
) -> document::objects::AssocArrayItem {
    let position = placement.w_axis.truncate();
    let turned = (placement.x_axis.truncate() - DVec3::X).length() > 1e-12
        || (placement.y_axis.truncate() - DVec3::Y).length() > 1e-12;
    document::objects::AssocArrayItem {
        location,
        flags: if turned { 12 } else { 8 } | edit_flags,
        relative_transform: relative,
        uses_default_transform: !turned,
        x_direction: if turned {
            document::types::Vector3::ZERO
        } else {
            document::types::Vector3::new(position.x, position.y, position.z)
        },
        transform: if turned {
            placement.transpose().to_cols_array()
        } else {
            [0.0; 16]
        },
        first_handle,
        second_handle,
        ..Default::default()
    }
}

/// The items a file marks as replaced, with the record that lists them: the
/// mark goes with the item.
fn listed_items(document: &Document, array: &AssocArray) -> rustc_hash::FxHashMap<[i32; 3], Handle> {
    body(document, array.body)
        .into_iter()
        .flat_map(|body| &body.items)
        .filter(|item| item.flags & ITEM_LISTED != 0)
        .filter_map(|item| Some((item.location, item.second_handle?)))
        // An older build lost the list and kept the mark.
        .filter(|(_, list)| is_modify_body(document, *list))
        .collect()
}

/// [`update`]; with `restore` the replaced items show the source again.
/// `base` is the point items replaced just now were given.
fn rebuild(
    scene: &mut crate::scene::Scene,
    array: &AssocArray,
    changes: &[(&str, f64)],
    restore: bool,
    base: DVec3,
) -> Result<(), String> {
    let document = &scene.session.document;
    let (params, placements, path) = plan(document, array, changes)?;
    let template = item_template(document, array)?;
    let old_items: Vec<Handle> = document
        .block_records
        .iter()
        .find(|record| record.handle == array.array_block)
        .map(|record| record.entity_handles.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|handle| matches!(document.get_entity(*handle), Some(EntityType::Insert(_))))
        .collect();

    // Items erased, moved or replaced on their own keep that across the
    // rebuild. A replaced item is a reference to another block.
    let replaced: rustc_hash::FxHashMap<[i32; 3], String> = body(document, array.body)
        .filter(|_| !restore)
        .map(|body| {
            body.items
                .iter()
                .filter_map(|item| match document.get_entity(item.first_handle?) {
                    Some(EntityType::Insert(shown)) if !shown.block_name.eq_ignore_ascii_case(&template.block_name) => {
                        Some((item.location, shown.block_name.clone()))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let listed = if restore { Default::default() } else { listed_items(document, array) };
    let edited: rustc_hash::FxHashMap<[i32; 3], (i32, Option<[f64; 16]>)> =
        body(document, array.body)
            .map(|body| {
                body.items
                    .iter()
                    .filter(|item| item.flags & (ITEM_ERASED | ITEM_RELATIVE) != 0)
                    .map(|item| {
                        (
                            item.location,
                            (
                                item.flags & (ITEM_ERASED | ITEM_RELATIVE),
                                item.relative_transform,
                            ),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

    let document = &mut scene.session.document;
    for handle in &old_items {
        document.remove_entity(*handle);
    }
    let mut items = Vec::with_capacity(placements.len());
    let mut new_handles = Vec::with_capacity(placements.len());
    for (location, placement) in placements {
        let (mut edit_flags, relative) = edited.get(&location).copied().unwrap_or((0, None));
        let second_handle = listed.get(&location).copied();
        if second_handle.is_some() {
            edit_flags |= ITEM_LISTED;
        }
        if edit_flags & ITEM_ERASED != 0 {
            items.push(edited_array_item(
                location,
                &placement,
                edit_flags,
                relative,
                None,
                second_handle,
            ));
            continue;
        }
        let shown = match relative {
            Some(relative) => placement * DMat4::from_cols_array(&relative).transpose(),
            None => placement,
        };
        let mut insert = placed_item(&template, array.array_block, shown);
        let other = replaced.get(&location);
        if let Some(block) = other {
            insert.block_name.clone_from(block);
        }
        let handle = document
            .add_entity(EntityType::Insert(Box::new(insert)))
            .map_err(|error| error.to_string())?;
        items.push(edited_array_item(
            location,
            &placement,
            edit_flags,
            relative,
            Some(handle),
            second_handle,
        ));
        match other {
            Some(block) => {
                if let Some(record) = document.block_records.get_mut(block) {
                    record.insert_handles.retain(|handle| !old_items.contains(handle));
                    record.insert_handles.push(handle);
                }
            }
            None => new_handles.push(handle),
        }
    }
    if let Some(record) = document
        .block_records
        .iter_mut()
        .find(|record| record.handle == array.source_block)
    {
        record
            .insert_handles
            .retain(|handle| !old_items.contains(handle));
        record.insert_handles.extend(new_handles);
    }
    let values_in_action = action(document, array.action).is_some_and(|a| !a.values.is_empty());
    if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&array.body) {
        let array_body = match &mut object.data {
            AssociativeData::ArrayActionBody(body) => Some(&mut **body),
            AssociativeData::ArrayModifyActionBody(modify) => Some(&mut modify.body),
            _ => None,
        };
        if let Some(array_body) = array_body {
            array_body.items = items;
            if !values_in_action {
                array_body.parameter_body.values = params.clone();
            }
        }
    }
    if values_in_action {
        if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&array.action) {
            if let AssociativeData::Action(action) = &mut object.data {
                action.values = params;
            }
        }
    }
    if let Some((_, path)) = &path {
        refresh_row_profile(document, array.action, path);
    }
    list_replaced_items(document, array, base);
    scene.bump_geometry();
    Ok(())
}

/// The path's cached curve follows the path.
fn refresh_row_profile(document: &mut Document, array_action: Handle, path: &EntityType) {
    if let Some((action_type, subcurve_kind, curve)) =
        crate::scene::model::sweep_model::assoc_edge_curve(path)
    {
        let owned = action(document, array_action)
            .map(|action| action.owned_parameters.clone())
            .unwrap_or_default();
        for handle in owned {
            if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&handle) {
                if let AssociativeData::EdgeActionParam(edge) = &mut object.data {
                    if edge.single_dependency.action_param.name == "RowProfile" {
                        edge.action_type = action_type;
                        edge.subcurve_kind = subcurve_kind;
                        edge.curve = curve.clone();
                    }
                }
            }
        }
    }
}

/// Item flag: the item was erased on its own.
const ITEM_ERASED: i32 = 1;
/// Item flag: the item carries its own transform on top of its place.
const ITEM_RELATIVE: i32 = 2;
/// Item flag: the item was replaced, and its second handle names the
/// ACDBASSOCARRAYMODIFYACTIONBODY that lists it.
const ITEM_LISTED: i32 = 16;

/// What ARRAYEDIT does to one item.
#[derive(Clone, Copy, Debug)]
pub enum ItemEdit {
    Erase,
    /// Move by this world-space offset.
    Move(DVec3),
}

/// The location of the shown item nearest `point` (world).
pub fn nearest_item(document: &Document, array: &AssocArray, point: DVec3) -> Option<[i32; 3]> {
    let to_world = array_block_from_world(document, array.insert);
    body(document, array.body)?
        .items
        .iter()
        .filter_map(|item| {
            let Some(EntityType::Insert(insert)) = document.get_entity(item.first_handle?) else {
                return None;
            };
            let at = insert.insert_point;
            let world = to_world.transform_point3(DVec3::new(at.x, at.y, at.z));
            Some((item.location, world.distance_squared(point)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(location, _)| location)
}

/// Erase or move the item at `location` on its own; the array keeps it so
/// across later edits of its counts and spacings.
pub fn edit_item(
    scene: &mut crate::scene::Scene,
    array: &AssocArray,
    location: [i32; 3],
    edit: ItemEdit,
) -> Result<(), String> {
    let to_block = world_from_array_block(&scene.session.document, array.insert);
    let item = body(&scene.session.document, array.body)
        .and_then(|body| body.items.iter().find(|item| item.location == location))
        .cloned()
        .ok_or("no such array item")?;
    let mut flags = item.flags;
    let mut relative = item.relative_transform;
    match edit {
        ItemEdit::Erase => flags |= ITEM_ERASED,
        ItemEdit::Move(offset) => {
            // The item's own transform works in its frame: the block-space
            // offset is brought into it before being added.
            let place = stored_item_transform(&item);
            let old = relative.map_or(DMat4::IDENTITY, |r| DMat4::from_cols_array(&r).transpose());
            let shift = DMat4::from_translation(to_block.transform_vector3(offset));
            let new = place.inverse() * shift * place * old;
            relative = Some(new.transpose().to_cols_array());
            flags |= ITEM_RELATIVE;
        }
    }
    set_item_state(&mut scene.session.document, array, location, flags, relative);
    update(scene, array, &[])
}

/// Show `replacements` in place of the items at `locations`: they go into a
/// block of their own, their point `base` where the item's base point is.
/// The replacements themselves stay in the drawing.
pub fn replace_items(
    scene: &mut crate::scene::Scene,
    array: &AssocArray,
    replacements: &[Handle],
    base: DVec3,
    locations: &[[i32; 3]],
) -> Result<(), String> {
    let to_block = [crate::entities::transform::EntityTransform::Translate(-base)];
    let name = define_source_block(scene, replacements, &to_block)?;
    let document = &mut scene.session.document;
    if let Some(record) = document.block_records.get_mut(&name) {
        record.flags.anonymous = true;
        record.explodable = true;
    }
    let shown: Vec<Handle> = body(document, array.body)
        .into_iter()
        .flat_map(|body| &body.items)
        .filter(|item| locations.contains(&item.location))
        .filter_map(|item| item.first_handle)
        .collect();
    if shown.is_empty() {
        return Err("no such array item".into());
    }
    for handle in shown {
        if let Some(EntityType::Insert(item)) = document.get_entity_mut(handle) {
            item.block_name.clone_from(&name);
        }
    }
    // An item replaced before leaves the list it was in.
    if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&array.body) {
        if let AssociativeData::ArrayActionBody(body) = &mut object.data {
            for item in body.items.iter_mut().filter(|item| locations.contains(&item.location)) {
                item.flags &= !ITEM_LISTED;
                item.second_handle = None;
            }
        }
    }
    rebuild(scene, array, &[], false, base)
}

/// The dependencies of `action`, with their handles.
fn dependencies<'a>(
    document: &'a Document,
    action: &'a AssocAction,
) -> impl Iterator<Item = (Handle, &'a AssocDependency)> {
    action.dependencies.iter().filter_map(|link| Some((link.dependency, dependency(document, link.dependency)?)))
}

fn dependency_mut(document: &mut Document, handle: Handle) -> Option<&mut AssocDependency> {
    match document.objects.get_mut(&handle)? {
        ObjectType::Associative(object) => match &mut object.data {
            AssociativeData::Dependency(dependency) => Some(dependency),
            _ => None,
        },
        _ => None,
    }
}

/// Every action that lists replaced items: its handle, its list and itself.
fn replacements(document: &Document) -> impl Iterator<Item = (Handle, Handle, &AssocAction)> {
    document.objects.iter().filter_map(|(&handle, _)| {
        let action = action(document, handle)?;
        is_modify_body(document, action.action_body).then_some((handle, action.action_body, action))
    })
}

/// Bring the lists of the replaced items up to date with the array: AutoCAD
/// puts the source back (Reset) only for items in such a list. Items replaced
/// here get an action of their own, one for each block shown in their place,
/// as REPlace there makes one (#6467); a list no item is in any more goes.
fn list_replaced_items(document: &mut Document, array: &AssocArray, base: DVec3) {
    let Some(network) = action(document, array.action).map(|action| action.owning_network) else { return };
    let mut fresh: Vec<(Handle, Vec<[i32; 3]>)> = Vec::new();
    for item in body(document, array.body).into_iter().flat_map(|body| &body.items) {
        if item.second_handle.is_some() {
            continue;
        }
        let Some(EntityType::Insert(shown)) = item.first_handle.and_then(|handle| document.get_entity(handle)) else {
            continue;
        };
        match document.block_records.get(&shown.block_name).map(|record| record.handle) {
            Some(block) if block != array.source_block => match fresh.iter_mut().find(|(known, _)| *known == block) {
                Some((_, locations)) => locations.push(item.location),
                None => fresh.push((block, vec![item.location])),
            },
            _ => {}
        }
    }
    for (block, locations) in fresh {
        let Some(list) = new_replacement(document, network, array.array_block, block, base) else { return };
        if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&array.body) {
            if let AssociativeData::ArrayActionBody(body) = &mut object.data {
                for item in body.items.iter_mut().filter(|item| locations.contains(&item.location)) {
                    item.flags |= ITEM_LISTED;
                    item.second_handle = Some(list);
                }
            }
        }
    }

    let lists: Vec<(Handle, Handle)> = replacements(document)
        .filter(|(.., action)| {
            dependencies(document, action).any(|(_, dependency)| dependency.dependent_on == array.array_block)
        })
        .map(|(action, list, _)| (action, list))
        .collect();
    for (owner, list) in lists {
        let items: Vec<_> = body(document, array.body)
            .into_iter()
            .flat_map(|body| &body.items)
            .filter(|item| item.second_handle == Some(list))
            .cloned()
            .collect();
        if items.is_empty() {
            remove_replacement(document, network, owner);
        } else if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&list) {
            if let AssociativeData::ArrayModifyActionBody(modify) = &mut object.data {
                modify.item_locations = items.iter().map(|item| item.location).collect();
                modify.body.items = items;
            }
        }
    }
}

/// An action that shows `block` in place of items of `array_block`, its list
/// still empty; the handle of that list.
fn new_replacement(
    document: &mut Document,
    network: Handle,
    array_block: Handle,
    block: Handle,
    base: DVec3,
) -> Option<Handle> {
    use document::objects::{AssocActionBody, AssocActionDependency, AssocArrayModifyActionBody};
    // A copied array shows the same block, given the same point.
    let base = replacements(document)
        .filter(|(.., action)| dependencies(document, action).any(|(_, dependency)| dependency.dependent_on == block))
        .flat_map(|(.., action)| &action.owned_parameters)
        .find_map(|handle| match document.objects.get(handle)? {
            ObjectType::Associative(object) => match &object.data {
                AssociativeData::VertexActionParam(point) => Some(DVec3::new(point.point.x, point.point.y, point.point.z)),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or(base);
    let [action, list, write_dep, read_dep, parameter] = std::array::from_fn(|_| document.allocate_handle());
    let owned = |dependency| AssocActionDependency { is_owned: true, dependency };
    let Some(ObjectType::Associative(object)) = document.objects.get_mut(&network) else { return None };
    let AssociativeData::Network(actions) = &mut object.data else { return None };
    actions.network_action_index += 1;
    actions.actions.push(owned(action));
    let action_index = actions.network_action_index;
    register_array_classes(document);

    for (id, handle, target, write) in [(1, write_dep, array_block, true), (2, read_dep, block, false)] {
        // The dependencies on one object are a chain, the new one its end.
        let last = document.object_reactors(target).iter().copied().find(|&known| {
            dependency(document, known).is_some_and(|known| known.dependent_on == target && known.node.is_null())
        });
        if let Some(last) = last.and_then(|last| dependency_mut(document, last)) {
            last.node = handle;
        }
        let data = AssocDependency {
            class_version: 2,
            is_read_dependency: true,
            is_write_dependency: write,
            is_attached_to_object: true,
            is_delegating_to_owning_action: true,
            dependent_on: target,
            read_dependency: last.unwrap_or(Handle::NULL),
            dependency_body_id: id,
            ..Default::default()
        };
        let object = associative(handle, action, "ACDBASSOCDEPENDENCY", "AcDbAssocDependency", AssociativeData::Dependency(data));
        document.objects.insert(handle, object);
        document.add_object_reactor(target, handle);
    }
    document.objects.insert(parameter, vertex_param(parameter, action, "basePoint", base));
    let body = AssocArrayModifyActionBody {
        body: AssocArrayActionBody {
            action_body: AssocActionBody { version: 2 },
            version: 1,
            parameter_block: "AcDbAssocArrayModifyParameters".to_string(),
            item_class: "AcDbAssocArrayItem".to_string(),
            transform: DMat4::IDENTITY.to_cols_array(),
            ..Default::default()
        },
        ..Default::default()
    };
    document.objects.insert(
        list,
        associative(
            list,
            action,
            "ACDBASSOCARRAYMODIFYACTIONBODY",
            "AcDbAssocArrayModifyActionBody",
            AssociativeData::ArrayModifyActionBody(Box::new(body)),
        ),
    );
    let data = AssocAction {
        class_version: 2,
        owning_network: network,
        action_body: list,
        action_index,
        max_dependency_index: 2,
        dependencies: vec![owned(write_dep), owned(read_dep)],
        owned_parameters: vec![parameter],
        ..Default::default()
    };
    let object = associative(action, network, "ACDBASSOCACTION", "AcDbAssocAction", AssociativeData::Action(data));
    document.objects.insert(action, object);
    Some(list)
}

/// Take the action `handle` of [`new_replacement`] out with all it owns.
fn remove_replacement(document: &mut Document, network: Handle, handle: Handle) {
    let Some(action) = action(document, handle).cloned() else { return };
    if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&network) {
        if let AssociativeData::Network(network) = &mut object.data {
            network.actions.retain(|link| link.dependency != handle);
        }
    }
    for link in &action.dependencies {
        let Some((before, after)) = dependency(document, link.dependency).map(|d| (d.read_dependency, d.node)) else {
            continue;
        };
        if let Some(before) = dependency_mut(document, before) {
            before.node = after;
        }
        if let Some(after) = dependency_mut(document, after) {
            after.read_dependency = before;
        }
    }
    let links = action.dependencies.iter().map(|link| link.dependency);
    for owned in links.chain(action.owned_parameters.iter().copied()).chain([action.action_body, handle]) {
        document.objects.remove(&owned);
    }
}

/// The point `name` of the array action `owner`.
fn vertex_param(handle: Handle, owner: Handle, name: &str, point: DVec3) -> ObjectType {
    use document::objects::{AssocActionParam, AssocSingleDependencyActionParam, AssocVertexActionParam};
    associative(
        handle,
        owner,
        "ACDBASSOCVERTEXACTIONPARAM",
        "AcDbAssocVertexActionParam",
        AssociativeData::VertexActionParam(AssocVertexActionParam {
            single_dependency: AssocSingleDependencyActionParam {
                action_param: AssocActionParam {
                    is_r2013: 1,
                    version: 0,
                    name: name.to_string(),
                },
                ..Default::default()
            },
            point: document::types::Vector3::new(point.x, point.y, point.z),
        }),
    )
}

/// Bring every erased, moved or replaced item back to its place in the array.
pub fn reset_items(scene: &mut crate::scene::Scene, array: &AssocArray) -> Result<(), String> {
    let locations: Vec<[i32; 3]> = body(&scene.session.document, array.body)
        .map(|body| body.items.iter().map(|item| item.location).collect())
        .unwrap_or_default();
    for location in locations {
        let flags = body(&scene.session.document, array.body)
            .and_then(|body| body.items.iter().find(|item| item.location == location))
            .map_or(0, |item| item.flags);
        set_item_state(
            &mut scene.session.document,
            array,
            location,
            flags & !(ITEM_ERASED | ITEM_RELATIVE),
            None,
        );
    }
    rebuild(scene, array, &[], true, DVec3::ZERO)
}

fn set_item_state(
    document: &mut Document,
    array: &AssocArray,
    location: [i32; 3],
    flags: i32,
    relative: Option<[f64; 16]>,
) {
    if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&array.body) {
        let body = match &mut object.data {
            AssociativeData::ArrayActionBody(body) => Some(&mut **body),
            AssociativeData::ArrayModifyActionBody(modify) => Some(&mut modify.body),
            _ => None,
        };
        if let Some(item) =
            body.and_then(|body| body.items.iter_mut().find(|item| item.location == location))
        {
            item.flags = flags;
            item.relative_transform = relative;
        }
    }
}

/// One item reference of the array, as the items are copied from.
fn item_template(
    document: &Document,
    array: &AssocArray,
) -> Result<document::entities::Insert, String> {
    let mut item = body(document, array.body)
        .ok_or("array body missing")?
        .items
        .iter()
        .filter_map(|item| item.first_handle)
        .find_map(|handle| match document.get_entity(handle) {
            Some(EntityType::Insert(insert)) => Some(insert.as_ref().clone()),
            _ => None,
        })
        .ok_or("array has no item reference")?;
    // The first item can be one that was replaced.
    if let Some(record) = document.block_records.iter().find(|record| record.handle == array.source_block) {
        item.block_name.clone_from(&record.name);
    }
    Ok(item)
}

/// An item reference in the array block at `placement`.
fn placed_item(
    template: &document::entities::Insert,
    owner: Handle,
    placement: DMat4,
) -> document::entities::Insert {
    let mut insert = template.clone();
    insert.common.handle = Handle::NULL;
    insert.common.owner_handle = owner;
    insert.common.reactors.clear();
    insert.common.xdictionary_handle = None;
    let position = placement.w_axis.truncate();
    insert.insert_point = document::types::Vector3::new(position.x, position.y, position.z);
    insert.rotation = placement.x_axis.y.atan2(placement.x_axis.x);
    insert
}

/// Array-block to world coordinates: where the array reference puts its block.
pub fn world_from_array_block(document: &Document, insert: Handle) -> DMat4 {
    array_block_from_world(document, insert).inverse()
}

/// The items an edit with `changes` would give, as world-space references
/// of the source block, without touching the drawing: the live preview of
/// an array grip drag. Empty when the array cannot be shown that way (a
/// reference that is not in the plan view).
pub fn preview_items(
    document: &Document,
    array: &AssocArray,
    changes: &[(&str, f64)],
) -> Vec<EntityType> {
    let Some(EntityType::Insert(reference)) = document.get_entity(array.insert) else {
        return Vec::new();
    };
    let normal = DVec3::new(reference.normal.x, reference.normal.y, reference.normal.z);
    if (normal - DVec3::Z).length() > 1e-9 {
        return Vec::new();
    }
    let (Ok((_, placements, _)), Ok(template)) = (
        plan(document, array, changes),
        item_template(document, array),
    ) else {
        return Vec::new();
    };
    let to_world = world_from_array_block(document, array.insert);
    placements
        .into_iter()
        .map(|(_, placement)| {
            let mut item = placed_item(&template, Handle::NULL, placement);
            let at = to_world.transform_point3(placement.w_axis.truncate());
            item.insert_point = document::types::Vector3::new(at.x, at.y, at.z);
            item.rotation += reference.rotation;
            item.set_x_scale(item.x_scale() * reference.x_scale());
            item.set_y_scale(item.y_scale() * reference.y_scale());
            item.set_z_scale(item.z_scale() * reference.z_scale());
            item.common.layer = reference.common.layer.clone();
            EntityType::Insert(Box::new(item))
        })
        .collect()
}

/// The parameters and item placements (array-block coordinates) an edit
/// with `changes` gives, and the path of a path array.
#[allow(clippy::type_complexity)]
pub fn plan(
    document: &Document,
    array: &AssocArray,
    changes: &[(&str, f64)],
) -> Result<
    (
        Vec<AssocValueParam>,
        Vec<([i32; 3], DMat4)>,
        Option<(Handle, EntityType)>,
    ),
    String,
> {
    let mut params = value_params(document, array).to_vec();
    let center = match array.kind {
        ArrayKind::Polar => polar_center(document, array).ok_or("array has no first item")?,
        _ => DVec3::ZERO,
    };
    for (name, value) in changes {
        set_param_value(&mut params, name, *value);
    }
    if array.kind == ArrayKind::Polar
        && changes
            .iter()
            .any(|(name, _)| matches!(*name, "Items" | "FillAngle"))
    {
        let fill = param_value(&params, "FillAngle").unwrap_or(std::f64::consts::TAU);
        let count = param_value(&params, "Items").unwrap_or(1.0).max(1.0);
        let spacing = polar_item_spacing(count, fill);
        set_param_value(&mut params, "ItemSpacing", spacing);
    }
    let normal = base_normal(document, array);
    let path = (array.kind == ArrayKind::Path)
        .then(|| path_entity(document, array))
        .flatten();
    let placements: Vec<([i32; 3], DMat4)> = match array.kind {
        ArrayKind::Rectangular => rectangular_items(&params, column_axis(document, array), normal)
            .into_iter()
            .map(|(location, offset)| (location, DMat4::from_translation(offset)))
            .collect(),
        ArrayKind::Polar => polar_items(&params, center, normal),
        ArrayKind::Path => {
            let (_, path) = path.as_ref().ok_or("the array's path is gone")?;
            // Divide keeps the count and spreads it over the path.
            if param_value(&params, "Method") == Some(0.0) {
                if let Some(curve) = crate::entities::curve::entity_curve(path) {
                    let gaps = param_value(&params, "Items").unwrap_or(1.0)
                        - if curve.is_closed() { 0.0 } else { 1.0 };
                    set_param_value(&mut params, "ItemSpacing", curve.length() / gaps.max(1.0));
                }
            }
            // The path gives world placements; the items live in the array
            // block, so undo where the array reference puts that block.
            let to_block = array_block_from_world(document, array.insert);
            path_items(&params, path)
                .into_iter()
                .map(|(location, placement)| (location, to_block * placement))
                .collect()
        }
    };
    if placements.is_empty() {
        return Err("the array has no items to place".into());
    }
    Ok((params, placements, path))
}

/// Class records the array objects need, with the values the reference
/// product writes: (DXF name, class name, DWG version, maintenance version).
const ARRAY_CLASSES: &[(&str, &str, i32, i32)] = &[
    ("ACDBASSOCNETWORK", "AcDbAssocNetwork", 27, 45),
    ("ACDBASSOCACTION", "AcDbAssocAction", 27, 45),
    ("ACDBASSOCDEPENDENCY", "AcDbAssocDependency", 27, 50),
    ("ACDBASSOCARRAYMODIFYACTIONBODY", "AcDbAssocArrayModifyActionBody", 29, 55),
    ("ACDBASSOCARRAYMODIFYPARAMETERS", "AcDbAssocArrayModifyParameters", 29, 55),
    (
        "ACDBASSOCVERTEXACTIONPARAM",
        "AcDbAssocVertexActionParam",
        27,
        50,
    ),
    (
        "ACDBASSOCEDGEACTIONPARAM",
        "AcDbAssocEdgeActionParam",
        27,
        50,
    ),
    (
        "ACDBASSOCARRAYACTIONBODY",
        "AcDbAssocArrayActionBody",
        29,
        55,
    ),
    (
        "ACDBASSOCARRAYRECTANGULARPARAMETERS",
        "AcDbAssocArrayRectangularParameters",
        29,
        55,
    ),
    (
        "ACDBASSOCARRAYPOLARPARAMETERS",
        "AcDbAssocArrayPolarParameters",
        29,
        55,
    ),
    (
        "ACDBASSOCARRAYPATHPARAMETERS",
        "AcDbAssocArrayPathParameters",
        29,
        55,
    ),
];

fn register_array_classes(document: &mut Document) {
    for &(dxf_name, cpp_class_name, dwg_version, maintenance_version) in ARRAY_CLASSES {
        if document.classes.get_by_name(dxf_name).is_some() {
            continue;
        }
        document.classes.add_or_update(document::classes::DxfClass {
            dxf_name: dxf_name.to_string(),
            cpp_class_name: cpp_class_name.to_string(),
            application_name: "ObjectDBX Classes".to_string(),
            proxy_flags: document::classes::ProxyFlags(1025),
            instance_count: 0,
            was_zombie: false,
            is_an_entity: false,
            class_number: 0,
            item_class_id: 0x1F3,
            dwg_version,
            maintenance_version,
            unknown1: 0,
            unknown2: 0,
        });
    }
}

pub fn next_anonymous_name(document: &Document) -> String {
    let next = document
        .block_records
        .iter()
        .filter_map(|record| record.name.strip_prefix("*U")?.parse::<u64>().ok())
        .max()
        .map_or(1, |n| n + 1);
    format!("*U{next}")
}

pub fn associative(
    handle: Handle,
    owner: Handle,
    dxf_name: &str,
    cpp_class_name: &str,
    data: AssociativeData,
) -> ObjectType {
    let mut object = document::objects::AssociativeObject::new(dxf_name, cpp_class_name);
    object.handle = handle;
    object.owner = owner;
    object.data = data;
    ObjectType::Associative(object)
}

fn dictionary_entry(document: &Document, dictionary: Handle, key: &str) -> Option<Handle> {
    match document.objects.get(&dictionary)? {
        ObjectType::Dictionary(dictionary) => dictionary.get(key),
        _ => None,
    }
}

/// A dictionary stored under `key` in `parent`, created when absent.
fn child_dictionary(document: &mut Document, parent: Handle, key: &str) -> Handle {
    if let Some(handle) = dictionary_entry(document, parent, key).filter(|handle| {
        matches!(
            document.objects.get(handle),
            Some(ObjectType::Dictionary(_))
        )
    }) {
        return handle;
    }
    let handle = document.allocate_handle();
    let mut dictionary = document::objects::Dictionary::new();
    dictionary.handle = handle;
    dictionary.owner = parent;
    dictionary.reactors.push(parent);
    document
        .objects
        .insert(handle, ObjectType::Dictionary(dictionary));
    if let Some(ObjectType::Dictionary(parent)) = document.objects.get_mut(&parent) {
        parent.add_entry(key, handle);
    }
    handle
}

/// The network holding the actions of model space, created with the root
/// network above it when the drawing has none.
fn model_space_network(document: &mut Document) -> Handle {
    let model = document.header.model_space_block_handle;
    block_network(document, model)
}

/// The network holding the actions of the space (block record) `owner`,
/// created with the root network above it when the drawing has none.
pub fn block_network(document: &mut Document, owner: Handle) -> Handle {
    const KEY: &str = "ACAD_ASSOCNETWORK";
    let scope = document.ensure_extension_dictionary(owner);
    let holder = child_dictionary(document, scope, KEY);
    if let Some(network) = dictionary_entry(document, holder, KEY).filter(|handle| {
        matches!(
            document.objects.get(handle),
            Some(ObjectType::Associative(object))
                if matches!(object.data, AssociativeData::Network(_))
        )
    }) {
        return network;
    }
    let root_holder = child_dictionary(document, document.header.named_objects_dict_handle, KEY);
    let root = match dictionary_entry(document, root_holder, KEY) {
        Some(root)
            if matches!(
                document.objects.get(&root),
                Some(ObjectType::Associative(_))
            ) =>
        {
            root
        }
        _ => {
            let root = document.allocate_handle();
            let network = document::objects::AssocNetwork {
                action: AssocAction {
                    class_version: 2,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut object = associative(
                root,
                root_holder,
                "ACDBASSOCNETWORK",
                "AcDbAssocNetwork",
                AssociativeData::Network(Box::new(network)),
            );
            if let ObjectType::Associative(object) = &mut object {
                object.reactors.push(root_holder);
            }
            document.objects.insert(root, object);
            if let Some(ObjectType::Dictionary(holder)) = document.objects.get_mut(&root_holder) {
                holder.add_entry(KEY, root);
            }
            root
        }
    };
    let network = document.allocate_handle();
    let mut object = associative(
        network,
        holder,
        "ACDBASSOCNETWORK",
        "AcDbAssocNetwork",
        AssociativeData::Network(Box::new(document::objects::AssocNetwork {
            action: AssocAction {
                class_version: 2,
                owning_network: root,
                ..Default::default()
            },
            ..Default::default()
        })),
    );
    if let ObjectType::Associative(object) = &mut object {
        object.reactors.push(holder);
    }
    document.objects.insert(network, object);
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&holder) {
        dictionary.add_entry(KEY, network);
    }
    if let Some(ObjectType::Associative(object)) = document.objects.get_mut(&root) {
        if let AssociativeData::Network(root) = &mut object.data {
            root.network_action_index += 1;
            root.actions.push(document::objects::AssocActionDependency {
                is_owned: false,
                dependency: network,
            });
        }
    }
    network
}

fn value_param(name: &str, unit_type: i32, value: f64, whole: bool) -> AssocValueParam {
    let variant = if whole {
        document::objects::AssocEvalVariant {
            code: 90,
            value: AssocEvalValue::Long(value.round() as i32),
        }
    } else {
        document::objects::AssocEvalVariant {
            code: 40,
            value: AssocEvalValue::Real(value),
        }
    };
    AssocValueParam {
        name: name.to_string(),
        unit_type,
        variables: vec![document::objects::AssocValueParamVariable {
            value: variant,
            handle: Handle::NULL,
        }],
        ..Default::default()
    }
}

/// The value parameters of a new rectangular array, in the order the
/// reference product writes them.
pub fn rectangular_params(
    columns: u32,
    rows: u32,
    column_spacing: f64,
    row_spacing: f64,
) -> Vec<AssocValueParam> {
    vec![
        value_param("AlignItems", 0, 0.0, true),
        value_param("AxesAngle", 2, std::f64::consts::FRAC_PI_2, false),
        value_param("ItemSpacing", 1, column_spacing, false),
        value_param("Items", 0, f64::from(columns), true),
        value_param("LevelSpacing", 1, 1.0, false),
        value_param("Levels", 0, 1.0, true),
        value_param("RowElevation", 1, 0.0, false),
        value_param("RowSpacing", 1, row_spacing, false),
        value_param("Rows", 0, f64::from(rows), true),
    ]
}

/// Signed step in radians. A partial arc includes both endpoints, while
/// a full turn must not place the last item on top of the first.
pub fn polar_item_spacing(count: f64, fill_angle: f64) -> f64 {
    if (fill_angle.abs() - std::f64::consts::TAU).abs() < 1e-9 {
        fill_angle / count.max(1.0)
    } else if count > 1.0 {
        fill_angle / (count - 1.0)
    } else {
        0.0
    }
}

/// The value parameters of a new polar array.
pub fn polar_params(
    items: u32,
    fill_angle: f64,
    radius: f64,
    start_angle: f64,
) -> Vec<AssocValueParam> {
    let count = f64::from(items.max(1));
    let spacing = polar_item_spacing(count, fill_angle);
    vec![
        value_param("FillAngle", 2, fill_angle, false),
        value_param("ItemSpacing", 2, spacing, false),
        value_param("Items", 0, count, true),
        value_param("LevelSpacing", 1, 1.0, false),
        value_param("Levels", 0, 1.0, true),
        value_param("RowElevation", 1, 0.0, false),
        value_param("RowSpacing", 1, radius.abs().max(1.0), false),
        value_param("Rows", 0, 1.0, true),
        value_param("Radius", 1, radius, false),
        value_param("StartAngle", 2, start_angle, false),
    ]
}

impl crate::scene::Scene {
    /// Place again the items of every path array whose path is among
    /// `changes`, so the array follows its path. Returns the array
    /// references it re-placed.
    pub fn refresh_associative_path_arrays(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        let mut arrays: Vec<AssocArray> = Vec::new();
        for (handle, kind) in changes {
            if matches!(kind, crate::scene::ChangeKind::Removed) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(*handle) else {
                continue;
            };
            for reactor in &entity.common().reactors {
                let Some(ObjectType::Associative(object)) = self.session.document.objects.get(reactor)
                else {
                    continue;
                };
                let AssociativeData::Dependency(watch) = &object.data else {
                    continue;
                };
                if !watch.is_read_dependency || watch.is_write_dependency {
                    continue;
                }
                // The array reference is what the action both reads and writes.
                let insert = action(&self.session.document, object.owner).and_then(|action| {
                    action.dependencies.iter().find_map(|link| {
                        let link = dependency(&self.session.document, link.dependency)?;
                        (link.is_read_dependency && link.is_write_dependency)
                            .then_some(link.dependent_on)
                    })
                });
                let Some(array) = insert.and_then(|insert| array_of_insert(&self.session.document, insert))
                else {
                    continue;
                };
                if array.kind == ArrayKind::Path && !arrays.iter().any(|a| a.insert == array.insert)
                {
                    arrays.push(array);
                }
            }
        }
        if arrays.is_empty() {
            return Vec::new();
        }
        // The items are rebuilt outside the entity delta.
        self.session.poison_undo_recording();
        arrays
            .into_iter()
            .filter(|array| update(self, array, &[]).is_ok())
            .map(|array| (array.insert, crate::scene::ChangeKind::Modified))
            .collect()
    }
}

/// The value parameters of a new path array, in the order the reference
/// product writes them. Measure keeps `spacing`; Divide (Method 0, the path
/// filled) derives it from the path's length.
pub fn path_params(items: u32, spacing: f64, divide: bool, reversed: bool) -> Vec<AssocValueParam> {
    vec![
        value_param("ItemSpacing", 1, spacing, false),
        value_param("Items", 0, f64::from(items.max(1)), true),
        value_param("LevelSpacing", 1, 1.0, false),
        value_param("Levels", 0, 1.0, true),
        value_param("RowElevation", 1, 1.0, false),
        value_param("RowSpacing", 1, spacing.abs().max(1.0), false),
        value_param("Rows", 0, 1.0, true),
        value_param("PathDirection", 0, if reversed { 0.0 } else { 1.0 }, true),
        value_param("AlignItems", 0, 1.0, true),
        value_param("FillPath", 0, if divide { 1.0 } else { 0.0 }, false),
        value_param("MaintainZ", 0, 1.0, false),
        value_param("TangentOrientationAngle", 0, 0.0, false),
        value_param("Orientation", 0, 1.0, true),
        value_param("Method", 0, if divide { 0.0 } else { 1.0 }, true),
    ]
}

/// What ARRAYRECT / ARRAYPOLAR / ARRAYPATH ask for an associative array.
#[derive(Clone, Debug, PartialEq)]
pub enum AssocArraySpec {
    Rectangular {
        columns: u32,
        rows: u32,
        levels: u32,
        column_spacing: f64,
        row_spacing: f64,
        level_spacing: f64,
    },
    Polar {
        center: DVec3,
        items: u32,
        fill_angle: f64,
    },
    Path {
        path: Handle,
        items: u32,
        spacing: f64,
        divide: bool,
        reversed: bool,
    },
}

/// Where the items of a new array go, by row, column and level.
fn first_placements(
    document: &Document,
    kind: ArrayKind,
    params: &[AssocValueParam],
    path: Option<Handle>,
) -> Result<Vec<([i32; 3], DMat4)>, String> {
    let normal = DVec3::Z;
    let placements: Vec<([i32; 3], DMat4)> = match kind {
        ArrayKind::Rectangular => rectangular_items(params, DVec3::X, normal)
            .into_iter()
            .map(|(location, offset)| (location, DMat4::from_translation(offset)))
            .collect(),
        ArrayKind::Polar => polar_items(params, DVec3::ZERO, normal),
        ArrayKind::Path => {
            let curve = path
                .and_then(|path| document.get_entity(path))
                .ok_or("the path is gone")?;
            path_items(params, curve)
        }
    };
    if placements.is_empty() {
        return Err("the array has no items to place".into());
    }
    Ok(placements)
}

/// The moves that bring the sources' copies into the source block's own frame.
fn moves_into_source_block(
    kind: ArrayKind,
    first: DMat4,
    source_point: DVec3,
) -> Vec<crate::entities::transform::EntityTransform> {
    // The source block holds the objects as the first item draws them: a
    // path array's first item sits on the path, turned to it, so the
    // objects keep where they are drawn.
    match kind {
        ArrayKind::Path => {
            let turn = first.x_axis.y.atan2(first.x_axis.x);
            vec![
                crate::entities::transform::EntityTransform::Translate(-first.w_axis.truncate()),
                crate::entities::transform::EntityTransform::Rotate {
                    center: DVec3::ZERO,
                    axis: DVec3::Z,
                    angle_rad: -turn,
                },
            ]
        }
        _ => vec![crate::entities::transform::EntityTransform::Translate(
            -source_point,
        )],
    }
}

/// The two anonymous blocks of a new array.
struct ArrayBlocks {
    source_block: Handle,
    array_block: Handle,
    array_name: String,
    /// The item references inside the array block, in placement order.
    item_handles: Vec<Handle>,
}

/// Define the anonymous block holding one reference to the source block per
/// placement, and mark both blocks as the array's own.
fn define_item_block(
    scene: &mut crate::scene::Scene,
    source_name: String,
    placements: &[([i32; 3], DMat4)],
) -> Result<ArrayBlocks, String> {
    let item = |offset: DMat4| {
        let position = offset.w_axis.truncate();
        let mut insert = document::entities::Insert::new(
            source_name.clone(),
            document::types::Vector3::new(position.x, position.y, position.z),
        );
        insert.rotation = offset.x_axis.y.atan2(offset.x_axis.x);
        insert.common.layer = "0".to_string();
        insert.common.color = document::types::Color::ByBlock;
        insert.common.linetype = "ByBlock".to_string();
        insert.common.line_weight = document::types::LineWeight::ByBlock;
        insert.common.transparency = document::types::Transparency::ByBlock;
        EntityType::Insert(Box::new(insert))
    };
    let array_name = next_anonymous_name(&scene.session.document);
    scene.define_block_raw(
        &array_name,
        document::types::Vector3::ZERO,
        placements
            .iter()
            .map(|(_, placement)| item(*placement))
            .collect(),
    );
    let record = |document: &Document, name: &str| {
        document
            .block_records
            .get(name)
            .map(|record| (record.handle, record.entity_handles.clone()))
    };
    let (source_block, _) = record(&scene.session.document, &source_name).ok_or("source block")?;
    let (array_block, item_handles) = record(&scene.session.document, &array_name).ok_or("array block")?;
    for name in [&source_name, &array_name] {
        if let Some(record) = scene.session.document.block_records.get_mut(name) {
            record.flags.anonymous = true;
            record.explodable = true;
            record.scale_uniformly = *name == array_name;
        }
    }
    if let Some(record) = scene.session.document.block_records.get_mut(&source_name) {
        record.insert_handles = item_handles.clone();
    }
    Ok(ArrayBlocks {
        source_block,
        array_block,
        array_name,
        item_handles,
    })
}

/// The parameter naming one point of an array action.
fn add_vertex_param(document: &mut Document, action: Handle, name: &str, point: DVec3) -> Handle {
    let handle = document.allocate_handle();
    document.objects.insert(handle, vertex_param(handle, action, name, point));
    handle
}

/// The parameter keeping the curve of a path array's path. None when the path
/// has no curve to keep.
fn add_row_profile_param(
    document: &mut Document,
    action: Handle,
    path: Handle,
    path_dep: Handle,
) -> Option<Handle> {
    use document::objects::{AssocActionParam, AssocSingleDependencyActionParam};
    let (action_type, subcurve_kind, curve) = document
        .get_entity(path)
        .and_then(crate::scene::model::sweep_model::assoc_edge_curve)?;
    let handle = document.allocate_handle();
    document.objects.insert(
        handle,
        associative(
            handle,
            action,
            "ACDBASSOCEDGEACTIONPARAM",
            "AcDbAssocEdgeActionParam",
            AssociativeData::EdgeActionParam(document::objects::AssocEdgeActionParam {
                single_dependency: AssocSingleDependencyActionParam {
                    action_param: AssocActionParam {
                        is_r2013: 1,
                        version: 0,
                        name: "RowProfile".to_string(),
                    },
                    dependency: path_dep,
                    ..Default::default()
                },
                parameter: Handle::NULL,
                has_action: true,
                action_type,
                subcurve_kind,
                curve,
            }),
        ),
    );
    Some(handle)
}

/// One dependency of an array action: its handle, whether it reads and
/// writes, its order and the object it depends on.
type DependencyLink = (Handle, bool, bool, i32, Handle);

/// Store the dependencies of `action`, numbered in the order given.
fn add_dependencies(document: &mut Document, action: Handle, links: &[DependencyLink]) {
    for (id, (handle, read, write, order, target)) in (1..).zip(links.iter().copied()) {
        document.objects.insert(
            handle,
            associative(
                handle,
                action,
                "ACDBASSOCDEPENDENCY",
                "AcDbAssocDependency",
                AssociativeData::Dependency(AssocDependency {
                    class_version: 2,
                    is_read_dependency: read,
                    is_write_dependency: write,
                    is_attached_to_object: true,
                    is_delegating_to_owning_action: true,
                    order,
                    dependent_on: target,
                    dependency_body_id: id,
                    ..Default::default()
                }),
            ),
        );
    }
}

/// The action body's record of the item drawn by `handle`.
fn placed_array_item(
    location: [i32; 3],
    placement: &DMat4,
    handle: Handle,
) -> document::objects::AssocArrayItem {
    let position = placement.w_axis.truncate();
    let turned = (placement.x_axis.truncate() - DVec3::X).length() > 1e-12;
    document::objects::AssocArrayItem {
        location,
        flags: if turned { 12 } else { 8 },
        uses_default_transform: !turned,
        x_direction: if turned {
            document::types::Vector3::ZERO
        } else {
            document::types::Vector3::new(position.x, position.y, position.z)
        },
        transform: if turned {
            placement.transpose().to_cols_array()
        } else {
            [0.0; 16]
        },
        first_handle: Some(handle),
        ..Default::default()
    }
}

/// List `action` in its network. Returns the index the network gives it.
pub(super) fn append_network_action(
    document: &mut Document,
    network: Handle,
    action: Handle,
) -> Option<i32> {
    match document.objects.get_mut(&network) {
        Some(ObjectType::Associative(object)) => match &mut object.data {
            AssociativeData::Network(network) => {
                network.network_action_index += 1;
                network
                    .actions
                    .push(document::objects::AssocActionDependency {
                        is_owned: true,
                        dependency: action,
                    });
                Some(network.network_action_index)
            }
            _ => None,
        },
        _ => None,
    }
}

/// An anonymous block with copies of `sources`, each moved by `to_block`;
/// its name.
fn define_source_block(
    scene: &mut crate::scene::Scene,
    sources: &[Handle],
    to_block: &[crate::entities::transform::EntityTransform],
) -> Result<String, String> {
    let mut entities: Vec<EntityType> = sources
        .iter()
        .filter_map(|handle| scene.session.document.get_entity(*handle).cloned())
        .collect();
    if entities.is_empty() {
        return Err("nothing to array".into());
    }
    for entity in &mut entities {
        for transform in to_block {
            crate::entities::dispatch::apply_transform(entity, transform);
        }
    }
    let originals: Vec<Handle> = sources
        .iter()
        .copied()
        .filter(|handle| scene.session.document.get_entity(*handle).is_some())
        .collect();
    let source_name = next_anonymous_name(&scene.session.document);
    scene.define_block_raw(&source_name, document::types::Vector3::ZERO, entities);
    // The copies must not keep the sources' extension dictionaries.
    if let Some(record) = scene.session.document.block_records.get(&source_name) {
        let copies = record.entity_handles.clone();
        // A table in the block evaluates fields of its own: the sources,
        // which own the fields its cells name, are erased below.
        for (source, copy) in originals.iter().zip(&copies) {
            let fields = match scene.session.document.get_entity(*source) {
                Some(EntityType::Table(table)) => {
                    super::table_fields::table_fields(&scene.session.document, table)
                }
                _ => Vec::new(),
            };
            if !fields.is_empty() {
                super::table_fields::adopt_table_fields(
                    &mut scene.session.document,
                    *copy,
                    *source,
                    &fields,
                );
            }
        }
        let members = originals.iter().copied().zip(copies.iter().copied()).collect();
        scene.session.own_copied_xdicts(originals, copies);
        ocs_session::copy_fixups::remap_leader_annotations(&mut scene.session.document, &members);
        scene.copy_hatch_associations(&members);
    }
    Ok(source_name)
}

/// Turn `sources` into an associative array: they move into an anonymous
/// source block whose origin is `source_point`, an anonymous array block
/// holds one reference to it per item, and an INSERT of the array block at
/// `base` takes their place, tied together by an array action in the
/// model-space network. A polar array turns about `base`. Returns the
/// array INSERT.
pub fn create(
    scene: &mut crate::scene::Scene,
    sources: &[Handle],
    source_point: DVec3,
    base: DVec3,
    kind: ArrayKind,
    params: Vec<AssocValueParam>,
    path: Option<Handle>,
) -> Result<Handle, String> {
    use document::objects::{AssocActionBody, AssocActionDependency};
    let placements = first_placements(&scene.session.document, kind, &params, path)?;
    let layer = scene.session.document.header.current_layer_name.clone();
    let to_block = moves_into_source_block(kind, placements[0].1, source_point);
    let source_name = define_source_block(scene, sources, &to_block)?;
    register_array_classes(&mut scene.session.document);
    let ArrayBlocks {
        source_block,
        array_block,
        array_name,
        item_handles,
    } = define_item_block(scene, source_name, &placements)?;

    let mut array_insert = document::entities::Insert::new(
        array_name,
        document::types::Vector3::new(base.x, base.y, base.z),
    );
    array_insert.common.layer = layer;
    let insert = scene.add_entity(EntityType::Insert(Box::new(array_insert)));
    // Only what the array took: the text of a leader may have been left out.
    scene.erase_entities_exact(sources);

    let document = &mut scene.session.document;
    let network = model_space_network(document);
    let [action, body, write_dep, read_dep, both_dep] =
        std::array::from_fn(|_| document.allocate_handle());
    let path_dep = path.map(|_| document.allocate_handle());
    let mut owned_parameters = Vec::new();
    let vertex_params = [
        ("BaseNormal", DVec3::Z),
        ("Origin", DVec3::ZERO),
        ("basePoint", DVec3::ZERO),
    ];
    for (name, point) in vertex_params {
        owned_parameters.push(add_vertex_param(document, action, name, point));
    }
    // A path array reads its path first, as the reference lists it, and
    // keeps the path's curve in its RowProfile parameter.
    let mut links = Vec::new();
    if let (Some(path), Some(path_dep)) = (path, path_dep) {
        links.push((path_dep, true, false, 0, path));
        if let Some(entity) = document.get_entity_mut(path) {
            entity.common_mut().reactors.push(path_dep);
        }
        owned_parameters.extend(add_row_profile_param(document, action, path, path_dep));
    }
    links.extend([
        (write_dep, false, true, 0, array_block),
        (read_dep, true, false, 0, source_block),
        (both_dep, true, true, i32::MIN, insert),
    ]);
    add_dependencies(document, action, &links);
    if let Some(EntityType::Insert(array)) = document.get_entity_mut(insert) {
        array.common.reactors.push(both_dep);
    }
    document.add_object_reactor(array_block, write_dep);
    document.add_object_reactor(source_block, read_dep);
    let items = placements
        .iter()
        .zip(&item_handles)
        .map(|((location, placement), handle)| placed_array_item(*location, placement, *handle))
        .collect();
    let parameter_block = match kind {
        ArrayKind::Polar => "AcDbAssocArrayPolarParameters",
        ArrayKind::Path => "AcDbAssocArrayPathParameters",
        ArrayKind::Rectangular => "AcDbAssocArrayRectangularParameters",
    };
    document.objects.insert(
        body,
        associative(
            body,
            action,
            "ACDBASSOCARRAYACTIONBODY",
            "AcDbAssocArrayActionBody",
            AssociativeData::ArrayActionBody(Box::new(AssocArrayActionBody {
                action_body: AssocActionBody { version: 2 },
                version: 1,
                parameter_block: parameter_block.to_string(),
                item_class: "AcDbAssocArrayItem".to_string(),
                items,
                transform: DMat4::from_translation(base).transpose().to_cols_array(),
                ..Default::default()
            })),
        ),
    );
    let action_index = append_network_action(document, network, action).unwrap_or(1);
    document.objects.insert(
        action,
        associative(
            action,
            network,
            "ACDBASSOCACTION",
            "AcDbAssocAction",
            AssociativeData::Action(AssocAction {
                class_version: 2,
                owning_network: network,
                action_body: body,
                action_index,
                max_dependency_index: links.len() as i32,
                dependencies: links
                    .iter()
                    .map(|&(dependency, ..)| AssocActionDependency {
                        is_owned: true,
                        dependency,
                    })
                    .collect(),
                owned_parameters,
                values: params,
                ..Default::default()
            }),
        ),
    );
    scene.bump_geometry();
    Ok(insert)
}

/// Build an associative array from `sources` per `spec`, its source block
/// based at their lower-left corner `source_point`.
pub fn create_from_spec(
    scene: &mut crate::scene::Scene,
    sources: &[Handle],
    source_point: DVec3,
    spec: &AssocArraySpec,
) -> Result<Handle, String> {
    match *spec {
        AssocArraySpec::Rectangular {
            columns,
            rows,
            levels,
            column_spacing,
            row_spacing,
            level_spacing,
        } => {
            let mut params = rectangular_params(columns, rows, column_spacing, row_spacing);
            set_param_value(&mut params, "Levels", f64::from(levels));
            set_param_value(&mut params, "LevelSpacing", level_spacing);
            create(
                scene,
                sources,
                source_point,
                source_point,
                ArrayKind::Rectangular,
                params,
                None,
            )
        }
        AssocArraySpec::Polar {
            center,
            items,
            fill_angle,
        } => {
            // The array turns about an axis along Z through the centre: the
            // centre's own height must not move the objects.
            let center = center.with_z(source_point.z);
            let offset = source_point - center;
            let params = polar_params(
                items,
                fill_angle,
                offset.truncate().length(),
                offset.y.atan2(offset.x),
            );
            create(
                scene,
                sources,
                source_point,
                center,
                ArrayKind::Polar,
                params,
                None,
            )
        }
        AssocArraySpec::Path {
            path,
            items,
            spacing,
            divide,
            reversed,
        } => create(
            scene,
            sources,
            source_point,
            DVec3::ZERO,
            ArrayKind::Path,
            path_params(items, spacing, divide, reversed),
            Some(path),
        ),
    }
}

/// Whether a source object can go into a copied array's own source block.
/// Objects tied to other objects in ways a block copy does not carry
/// (dimensions with their own blocks, leaders, associative hatches,
/// attributes, nested arrays) keep the copy on the shared blocks.
fn clonable_source_member(document: &Document, entity: &EntityType) -> bool {
    match entity {
        EntityType::Dimension(_) | EntityType::Leader(_) | EntityType::MultiLeader(_) => false,
        EntityType::Hatch(hatch) => !hatch.is_associative,
        // Attributes get their own handles and extension dictionaries with
        // the reference they belong to.
        EntityType::Insert(insert) => array_of_insert(document, insert.common.handle).is_none(),
        _ => true,
    }
}

/// The path dependency a copy leaves behind, with the path: a path array
/// copied without its path keeps the path as a stored curve and drops its
/// dependency on it, so moving the original path leaves the copy alone.
fn detached_path(
    document: &Document,
    array: &AssocArray,
    source_action: &AssocAction,
    copied: &rustc_hash::FxHashMap<Handle, Handle>,
) -> Option<(Handle, EntityType)> {
    match path_entity(document, array) {
        Some((path, entity)) if array.kind == ArrayKind::Path && !copied.contains_key(&path) => {
            source_action
                .dependencies
                .iter()
                .find(|link| {
                    dependency(document, link.dependency).is_some_and(|dependency| {
                        dependency.is_read_dependency
                            && !dependency.is_write_dependency
                            && dependency.dependent_on == path
                    })
                })
                .map(|link| (link.dependency, entity))
        }
        _ => None,
    }
}

/// Whether every object of an array's graph is one the clone can carry.
fn graph_is_clonable(document: &Document, objects: &[Handle]) -> bool {
    objects
        .iter()
        .all(|handle| match document.objects.get(handle) {
            Some(ObjectType::Associative(object)) => match &object.data {
                AssociativeData::Action(_)
                | AssociativeData::ArrayActionBody(_)
                | AssociativeData::VertexActionParam(_)
                | AssociativeData::EdgeActionParam(_) => true,
                AssociativeData::Dependency(dependency) => dependency.dependency_body.is_null(),
                _ => false,
            },
            _ => false,
        })
}

/// The objects of an array block, with the references to the block named
/// `source_name` left without a name, to be pointed at the copied one.
fn copied_items(
    document: &Document,
    array_record: &document::tables::BlockRecord,
    source_name: &str,
) -> Vec<(Handle, EntityType)> {
    array_record
        .entity_handles
        .iter()
        .filter_map(|&handle| {
            let mut entity = document.get_entity(handle)?.clone();
            if let EntityType::Insert(item) = &mut entity {
                if item.block_name.eq_ignore_ascii_case(source_name) {
                    item.block_name.clear();
                }
            }
            entity.common_mut().reactors.clear();
            entity.common_mut().xdictionary_handle = None;
            Some((handle, entity))
        })
        .collect()
}

/// How the objects of an array's graph change when they are copied.
struct GraphCopy {
    /// Old handles to new ones; a dropped object maps to the null handle.
    map: rustc_hash::FxHashMap<Handle, Handle>,
    /// What the copy's place adds to the body's transform.
    moved: DMat4,
    /// The path dependency the copy drops, and the curve it keeps instead.
    detached_dependency: Option<Handle>,
    detached_curve: Option<crate::scene::model::sweep_model::AssocCurve>,
}

impl GraphCopy {
    fn remap(&self, handle: &mut Handle) {
        if let Some(&to) = self.map.get(handle) {
            *handle = to;
        }
    }

    fn remap_values(&self, values: &mut [AssocValueParam]) {
        for value in values {
            for variable in &mut value.variables {
                self.remap(&mut variable.handle);
            }
            self.remap(&mut value.controlled_object_dependency);
        }
    }

    /// Copy the graph `objects` into the drawing. Returns the new action, and
    /// each new dependency with the object it depends on.
    fn copy_objects(
        &self,
        document: &mut Document,
        objects: &[Handle],
    ) -> (Handle, Vec<(Handle, Handle)>) {
        let mut dependencies = Vec::new();
        let mut new_action = Handle::NULL;
        for &old in objects {
            let Some(ObjectType::Associative(object)) = document.objects.get(&old) else {
                continue;
            };
            let mut object = object.clone();
            self.retarget(&mut object);
            match &object.data {
                AssociativeData::Action(_) => new_action = object.handle,
                AssociativeData::Dependency(dependency) => {
                    dependencies.push((object.handle, dependency.dependent_on));
                }
                _ => {}
            }
            document
                .objects
                .insert(object.handle, ObjectType::Associative(object));
        }
        (new_action, dependencies)
    }

    /// Point a cloned graph object at the copy's own objects.
    fn retarget(&self, object: &mut document::objects::AssociativeObject) {
        let remap = |handle: &mut Handle| self.remap(handle);
        remap(&mut object.handle);
        remap(&mut object.owner);
        object.reactors.iter_mut().for_each(remap);
        object.reactors.retain(|handle| !handle.is_null());
        object.xdictionary_handle = None;
        match &mut object.data {
            AssociativeData::Action(action) => {
                remap(&mut action.action_body);
                for link in &mut action.dependencies {
                    remap(&mut link.dependency);
                }
                action
                    .dependencies
                    .retain(|link| !link.dependency.is_null());
                action.owned_parameters.iter_mut().for_each(remap);
                self.remap_values(&mut action.values);
            }
            AssociativeData::ArrayActionBody(body) => {
                for item in &mut body.items {
                    item.first_handle.iter_mut().for_each(remap);
                    // The copy gets a list of its own below.
                    item.second_handle = None;
                    item.flags &= !ITEM_LISTED;
                }
                let parameters = &mut body.parameter_body;
                parameters.dependencies.iter_mut().for_each(remap);
                parameters.dependencies.retain(|handle| !handle.is_null());
                remap(&mut parameters.dependency);
                self.remap_values(&mut parameters.values);
                if body.transform.iter().any(|value| *value != 0.0) {
                    let placed = DMat4::from_cols_array(&body.transform).transpose();
                    body.transform = (self.moved * placed).transpose().to_cols_array();
                }
            }
            AssociativeData::Dependency(dependency) => {
                remap(&mut dependency.dependent_on);
                // The chain of the original's block is not the copy's.
                for link in [&mut dependency.read_dependency, &mut dependency.node] {
                    *link = self.map.get(link).copied().unwrap_or(Handle::NULL);
                }
            }
            AssociativeData::VertexActionParam(parameter) => {
                remap(&mut parameter.single_dependency.dependency);
            }
            AssociativeData::EdgeActionParam(parameter) => {
                if let Some((action_type, subcurve_kind, curve)) = self
                    .detached_curve
                    .as_ref()
                    .filter(|_| {
                        Some(parameter.single_dependency.dependency) == self.detached_dependency
                    })
                {
                    parameter.action_type = *action_type;
                    parameter.subcurve_kind = *subcurve_kind;
                    parameter.curve = curve.clone();
                }
                remap(&mut parameter.single_dependency.dependency);
                remap(&mut parameter.parameter);
            }
            _ => {}
        }
    }
}

/// Define the copy's source block, its objects owning their own extension
/// dictionaries and reacting only to each other.
fn define_source_copy(
    scene: &mut crate::scene::Scene,
    source_base: document::types::Vector3,
    members: Vec<(Handle, EntityType)>,
) -> Option<document::tables::BlockRecord> {
    let source_name = next_anonymous_name(&scene.session.document);
    let (old_members, member_entities): (Vec<Handle>, Vec<EntityType>) =
        members.into_iter().unzip();
    scene.define_block_raw(&source_name, source_base, member_entities);
    let new_source = scene.session.document.block_records.get(&source_name).cloned()?;
    scene.session.own_copied_xdicts(old_members.clone(), new_source.entity_handles.clone());
    let member_map: rustc_hash::FxHashMap<Handle, Handle> = old_members
        .iter()
        .copied()
        .zip(new_source.entity_handles.iter().copied())
        .collect();
    crate::scene::modify::remap_copied_reactors(&mut scene.session.document, &member_map);
    ocs_session::copy_fixups::remap_leader_annotations(&mut scene.session.document, &member_map);
    scene.copy_hatch_associations(&member_map);
    Some(new_source)
}

/// Define the copy's item block, its items drawing the new source block.
/// Returns the handles the items had, with the new block.
fn define_items_copy(
    scene: &mut crate::scene::Scene,
    array_base: document::types::Vector3,
    items: Vec<(Handle, EntityType)>,
    source_name: &str,
) -> Option<(Vec<Handle>, document::tables::BlockRecord)> {
    let array_name = next_anonymous_name(&scene.session.document);
    let (old_items, item_entities): (Vec<Handle>, Vec<EntityType>) = items
        .into_iter()
        .map(|(handle, mut entity)| {
            if let EntityType::Insert(item) = &mut entity {
                if item.block_name.is_empty() {
                    item.block_name = source_name.to_string();
                }
            }
            (handle, entity)
        })
        .unzip();
    scene.define_block_raw(&array_name, array_base, item_entities);
    let new_array = scene.session.document.block_records.get(&array_name).cloned()?;
    Some((old_items, new_array))
}

/// Give the copied source and item blocks the settings of the ones they come
/// from, and list the items that draw the new source block.
fn settle_copied_blocks(
    document: &mut Document,
    [source, array]: [&document::tables::BlockRecord; 2],
    [new_source, new_array]: [&document::tables::BlockRecord; 2],
) {
    for (name, old) in [(&new_source.name, source), (&new_array.name, array)] {
        if let Some(record) = document.block_records.get_mut(name) {
            record.flags.anonymous = true;
            record.explodable = old.explodable;
            record.scale_uniformly = old.scale_uniformly;
        }
    }
    let new_items: Vec<Handle> = new_array
        .entity_handles
        .iter()
        .copied()
        .filter(|handle| {
            matches!(document.get_entity(*handle),
                Some(EntityType::Insert(item)) if item.block_name == new_source.name)
        })
        .collect();
    if let Some(record) = document.block_records.get_mut(&new_source.name) {
        record.insert_handles = new_items;
    }
}

/// Give `copy`, a copy of the array reference `source`, an array of its own:
/// both anonymous blocks and the action with its body, dependencies and
/// parameters are cloned under fresh handles, so editing either array (or
/// its source objects) leaves the other alone. `copied` maps
/// the other objects copied with it: a path copied along becomes the copy's
/// path. Returns false, leaving the copy a plain reference to the shared
/// blocks, when the array holds something the clone cannot carry.
pub fn clone_array_for_copy(
    scene: &mut crate::scene::Scene,
    source: Handle,
    copy: Handle,
    copied: &rustc_hash::FxHashMap<Handle, Handle>,
) -> bool {
    let Some(array) = array_of_insert(&scene.session.document, source) else {
        return false;
    };
    let document = &scene.session.document;
    let Some(source_action) = action(document, array.action) else {
        return false;
    };
    let network = source_action.owning_network;
    let detached = detached_path(document, &array, source_action, copied);
    let detached_dependency = detached.as_ref().map(|(handle, _)| *handle);
    let mut objects = vec![array.action, array.body];
    objects.extend(
        source_action
            .dependencies
            .iter()
            .map(|link| link.dependency)
            .filter(|&handle| Some(handle) != detached_dependency),
    );
    objects.extend(source_action.owned_parameters.iter().copied());
    if !graph_is_clonable(document, &objects) {
        return false;
    }
    let record = |handle: Handle| {
        document
            .block_records
            .iter()
            .find(|record| record.handle == handle)
            .cloned()
    };
    let (Some(source_record), Some(array_record)) =
        (record(array.source_block), record(array.array_block))
    else {
        return false;
    };
    let base = |record: &document::tables::BlockRecord| match document
        .get_entity(record.block_entity_handle)
    {
        Some(EntityType::Block(block)) => block.base_point,
        _ => document::types::Vector3::ZERO,
    };
    let (source_base, array_base) = (base(&source_record), base(&array_record));
    let members: Vec<(Handle, EntityType)> = source_record
        .entity_handles
        .iter()
        .filter_map(|&handle| Some((handle, document.get_entity(handle)?.clone())))
        .collect();
    if members.is_empty()
        || !members
            .iter()
            .all(|(_, entity)| clonable_source_member(document, entity))
    {
        return false;
    }
    let items = copied_items(document, &array_record, &source_record.name);
    // The body places the array block in the world; the copy's block sits
    // where the copy's reference puts it.
    let moved =
        array_block_from_world(document, copy).inverse() * array_block_from_world(document, source);
    // The detached path's curve stays in the body's frame (the body transform
    // carries the copy's offset), as the file stores it.
    let detached_curve = match &detached {
        Some((_, path)) => {
            let Some(curve) = crate::scene::model::sweep_model::assoc_edge_curve(path) else {
                return false;
            };
            Some(curve)
        }
        None => None,
    };

    let Some(new_source) = define_source_copy(scene, source_base, members) else {
        return false;
    };
    let Some((old_items, new_array)) = define_items_copy(scene, array_base, items, &new_source.name)
    else {
        return false;
    };
    let document = &mut scene.session.document;
    settle_copied_blocks(document, [&source_record, &array_record], [&new_source, &new_array]);

    // The graph under fresh handles.
    let mut map: rustc_hash::FxHashMap<Handle, Handle> = objects
        .iter()
        .map(|&handle| (handle, document.allocate_handle()))
        .collect();
    map.extend(
        old_items
            .iter()
            .copied()
            .zip(new_array.entity_handles.iter().copied()),
    );
    map.insert(array.source_block, new_source.handle);
    map.insert(array.array_block, new_array.handle);
    map.insert(source, copy);
    for (&from, &to) in copied {
        map.entry(from).or_insert(to);
    }
    if let Some(handle) = detached_dependency {
        map.insert(handle, Handle::NULL);
    }
    let graph = GraphCopy {
        map,
        moved,
        detached_dependency,
        detached_curve,
    };
    let (new_action, dependencies) = graph.copy_objects(document, &objects);

    // Each dependency reacts on what it watches: the copy's reference,
    // its blocks and its path.
    if let Some(EntityType::Insert(reference)) = document.get_entity_mut(copy) {
        reference.block_name = new_array.name.clone();
        reference
            .common
            .reactors
            .retain(|reactor| !objects.contains(reactor));
    }
    for (dependency, target) in dependencies {
        if let Some(entity) = document.get_entity_mut(target) {
            let reactors = &mut entity.common_mut().reactors;
            if !reactors.contains(&dependency) {
                reactors.push(dependency);
            }
        } else {
            document.add_object_reactor(target, dependency);
        }
    }
    let index = append_network_action(document, network, new_action);
    if let (Some(index), Some(ObjectType::Associative(object))) =
        (index, document.objects.get_mut(&new_action))
    {
        if let AssociativeData::Action(action) = &mut object.data {
            action.action_index = index;
        }
    }
    let copied_array = AssocArray {
        insert: copy,
        action: new_action,
        body: graph.map.get(&array.body).copied().unwrap_or(Handle::NULL),
        array_block: new_array.handle,
        source_block: new_source.handle,
        kind: array.kind,
    };
    list_replaced_items(document, &copied_array, DVec3::ZERO);
    // The blocks and the graph live outside the entity delta.
    scene.session.poison_undo_recording();
    scene.bump_geometry();
    true
}

/// Most items one array may create, including the source. Every item becomes
/// a transform and then a copy of each selected object, so an unbounded typed
/// count exhausts memory before anything is drawn.
pub const MAX_ARRAY_ITEMS: u64 = 100_000;

/// Whether an array of `counts` (rows, columns, levels, ...) stays in bounds.
pub fn array_items_within_limit(counts: &[u64]) -> bool {
    counts
        .iter()
        .try_fold(1u64, |total, &count| total.checked_mul(count))
        .is_some_and(|total| total <= MAX_ARRAY_ITEMS)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod xdict_tests;

#[cfg(test)]
mod copy_tests;
