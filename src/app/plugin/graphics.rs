//! Graphics a plugin shows with existing objects (API v89, #5750): the ops
//! `entity.graphics_set@1` and `entity.graphics_clear@1`.
//!
//! The host draws the parts as part of the object: on screen and on a plot, in
//! its layer, colour and lineweight, highlighted and picked with it. They are
//! display state of the open drawing. Publishing them leaves the drawing
//! clean: no entity, no undo step, no new revision, and so no document-change
//! notification that would have the plugin publish again. They go with the
//! drawing, the object's plugin or a clear.

use document::entities::{
    Arc, Circle, Line, LwPolyline, LwVertex, Polyline3D, Solid, Text, TextHorizontalAlignment,
    TextVerticalAlignment,
};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use ocs_plugin_api::ops::{self, OpItemOutcome, OpItemResult, OpRequest, OpResponse};
use ocs_session::attached_graphics::{AttachedGraphics, PartLook};
use serde_json::Value;

use crate::app::plugin::ops::OpContext;

type Refusal = (&'static str, String);

fn invalid(message: impl Into<String>) -> Refusal {
    ("InvalidRequest", message.into())
}

/// Serves `entity.graphics_set@1`: each item replaces what the plugin shows
/// with one object. Every item is checked before the first is applied.
pub(crate) fn graphics_set(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    if let Some(refusal) = ops::check_registry_rules(request)? {
        return Ok(refusal);
    }
    let mut checked: Vec<Result<(Handle, Option<AttachedGraphics>), Refusal>> =
        request.items.iter().map(|item| set_item(context, &item.args_json)).collect();
    if checked.iter().all(Result::is_ok) {
        let owners: Vec<Handle> = checked.iter().flatten().map(|(owner, _)| *owner).collect();
        let new: usize = checked
            .iter()
            .flatten()
            .filter_map(|(_, graphics)| Some(graphics.as_ref()?.count()))
            .sum();
        let kept = context.session.attached_graphics().parts_of(context.plugin_id, &owners);
        if kept + new > ops::MAX_GRAPHICS_TOTAL_PARTS {
            return Ok(request.error_response(
                "TooManyParts",
                &format!(
                    "the plugin would show {} parts in this drawing; the cap is {}",
                    kept + new,
                    ops::MAX_GRAPHICS_TOTAL_PARTS
                ),
            ));
        }
        let changed: Vec<Handle> = checked
            .iter_mut()
            .flatten()
            .filter_map(|(owner, graphics)| {
                let store = context.session.attached_graphics_mut();
                store.set(context.plugin_id, *owner, graphics.take()).then_some(*owner)
            })
            .collect();
        context.session.redraw_attached(&changed);
        return Ok(answer(request, checked.into_iter().map(|item| {
            let (owner, _) = item?;
            Ok(serde_json::json!({
                "owner": format!("{:X}", owner.value()),
                "changed": changed.contains(&owner),
            }))
        })));
    }
    let held = checked.iter().any(Result::is_err);
    Ok(answer(request, checked.into_iter().map(|item| match item {
        Err(refusal) => Err(refusal),
        Ok(_) if held => Err(("NotApplied", "another item of the request was refused".to_owned())),
        Ok(_) => Ok(Value::Null),
    })))
}

/// Serves `entity.graphics_clear@1`: `{"owner": handle}` or `{"all": true}`.
pub(crate) fn graphics_clear(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    if let Some(refusal) = ops::check_registry_rules(request)? {
        return Ok(refusal);
    }
    let targets: Vec<Result<Option<Handle>, Refusal>> =
        request.items.iter().map(|item| clear_item(&item.args_json)).collect();
    if targets.iter().any(Result::is_err) {
        return Ok(answer(request, targets.into_iter().map(|item| match item {
            Err(refusal) => Err(refusal),
            Ok(_) => Err(("NotApplied", "another item of the request was refused".to_owned())),
        })));
    }
    let mut changed = Vec::new();
    let mut answers = Vec::new();
    for target in targets.into_iter().flatten() {
        let store = context.session.attached_graphics_mut();
        let cleared = match target {
            None => store.clear(context.plugin_id),
            Some(owner) if store.set(context.plugin_id, owner, None) => vec![owner],
            Some(_) => Vec::new(),
        };
        answers.push(Ok(serde_json::json!({ "cleared": cleared.len() })));
        changed.extend(cleared);
    }
    context.session.redraw_attached(&changed);
    Ok(answer(request, answers.into_iter()))
}

fn answer(
    request: &OpRequest,
    outcomes: impl Iterator<Item = Result<Value, Refusal>>,
) -> OpResponse {
    OpResponse {
        request_id: request.request_id,
        results: request
            .items
            .iter()
            .zip(outcomes)
            .map(|(item, outcome)| OpItemResult {
                item_id: item.item_id,
                outcome: match outcome {
                    Ok(summary) => OpItemOutcome::Applied { summary_json: summary.to_string() },
                    Err((code, message)) => OpItemOutcome::Rejected {
                        code: code.to_owned(),
                        message,
                        field_errors: Vec::new(),
                    },
                },
            })
            .collect(),
        undo_step: None,
    }
}

/// The item's arguments, with none but the `known` keys.
fn arguments(args_json: &str, known: &[&str]) -> Result<serde_json::Map<String, Value>, Refusal> {
    let Ok(Value::Object(map)) = serde_json::from_str(args_json) else {
        return Err(invalid("the item's arguments are not a JSON object"));
    };
    match map.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(invalid(format!("unknown argument {key:?}; known: {}", known.join(", ")))),
        None => Ok(map),
    }
}

fn owner_of(map: &serde_json::Map<String, Value>) -> Result<Handle, Refusal> {
    map.get("owner")
        .and_then(Value::as_str)
        .and_then(crate::plugin::reads::parse_handle)
        .ok_or_else(|| invalid("\"owner\" is the object's handle as hexadecimal text"))
}

fn clear_item(args_json: &str) -> Result<Option<Handle>, Refusal> {
    let map = arguments(args_json, &["owner", "all"])?;
    match (map.contains_key("owner"), map.get("all")) {
        (true, None) => owner_of(&map).map(Some),
        (false, Some(Value::Bool(true))) => Ok(None),
        _ => Err(invalid("graphics_clear takes \"owner\" or \"all\": true")),
    }
}

fn set_item(
    context: &OpContext<'_, '_>,
    args_json: &str,
) -> Result<(Handle, Option<AttachedGraphics>), Refusal> {
    let map = arguments(args_json, &["owner", "mode", "parts", "scales", "paper_anchor", "expected_rev"])?;
    let replaces = match map.get("mode").map(Value::as_str) {
        None | Some(Some("append")) => false,
        Some(Some("replace")) => true,
        _ => return Err(invalid("\"mode\" is \"append\" or \"replace\"")),
    };
    if let Some(expected) = map.get("expected_rev") {
        let revision = context.session.revision();
        if expected.as_u64() != Some(revision) {
            return Err((
                "StaleRevision",
                format!("the drawing is at revision {revision}, not {expected}"),
            ));
        }
    }
    let owner = owner_of(&map)?;
    let document = context.session.document();
    let entity = document.get_entity(owner).ok_or_else(|| {
        ("UnknownHandle", format!("the drawing has no object {:X}", owner.value()))
    })?;
    let space = entity.common().owner_handle;
    if !space.is_null() && !context.session.layout_blocks().contains(&space) {
        return Err((
            "UnsupportedOwner",
            "the object lies in a block definition; graphics go with objects of model or paper \
             space"
                .to_owned(),
        ));
    }
    let Some(parts) = map.get("parts").and_then(Value::as_array) else {
        return Err(invalid("graphics_set takes \"parts\" as a list"));
    };
    if parts.len() > ops::MAX_GRAPHICS_PARTS {
        return Err((
            "TooManyParts",
            format!("{} parts for one object; the cap is {}", parts.len(), ops::MAX_GRAPHICS_PARTS),
        ));
    }
    if parts.is_empty() && !map.contains_key("scales") {
        return Ok((owner, None));
    }
    if replaces {
        if !drawn_by_lines(entity) {
            return Err((
                "UnsupportedOwner",
                "\"replace\" stands in for a line, polyline, circle, arc, ellipse, spline, point \
                 or text; other objects take \"append\""
                    .to_owned(),
            ));
        }
        let holder = context.session.attached_graphics().replaced_by(owner);
        if let Some(other) = holder.filter(|other| *other != context.plugin_id) {
            return Err((
                "OwnerReplaced",
                format!("the plugin {other:?} already replaces what this object shows"),
            ));
        }
    }
    let paper_anchor = map.get("paper_anchor").map(|at| point(at, "paper_anchor")).transpose()?;
    let parts = part_list(parts)?;
    let scaled = match map.get("scales") {
        None => Vec::new(),
        Some(list) => scaled_parts(list)?,
    };
    let source = serde_json::json!([map.get("parts"), map.get("scales"), map.get("paper_anchor"), replaces]).to_string();
    Ok((owner, Some(AttachedGraphics { parts, scaled, paper_anchor, replaces, source })))
}

fn part_list(parts: &[Value]) -> Result<Vec<(EntityType, PartLook)>, Refusal> {
    parts
        .iter()
        .enumerate()
        .map(|(index, value)| {
            part(value).map_err(|message| ("InvalidPart", format!("part {index}: {message}")))
        })
        .collect()
}

/// An annotation scale, and the parts drawn in the views of it.
type ScaledParts = (f64, Vec<(EntityType, PartLook)>);

/// `[{"scale": 50, "parts": [...]}, ...]`: the parts for views of some
/// annotation scales.
fn scaled_parts(list: &Value) -> Result<Vec<ScaledParts>, Refusal> {
    let list = list.as_array().ok_or_else(|| invalid("\"scales\" is a list"))?;
    if list.len() > ops::MAX_GRAPHICS_SCALES {
        return Err((
            "TooManyParts",
            format!("{} scales for one object; the cap is {}", list.len(), ops::MAX_GRAPHICS_SCALES),
        ));
    }
    let mut scaled: Vec<ScaledParts> = Vec::new();
    for value in list {
        let entry = value.as_object().filter(|entry| entry.len() == 2);
        let scale = entry
            .and_then(|entry| entry.get("scale"))
            .and_then(Value::as_f64)
            .filter(|scale| scale.is_finite() && *scale > 0.0);
        let parts = entry.and_then(|entry| entry.get("parts")).and_then(Value::as_array);
        let (Some(scale), Some(parts)) = (scale, parts) else {
            return Err(invalid(
                "a scale is {\"scale\": drawing units of a paper unit, \"parts\": [...]}",
            ));
        };
        if scaled.iter().any(|(known, _)| (known - scale).abs() <= 1e-5 * scale) {
            return Err(invalid(format!("the scale {scale} is there twice")));
        }
        if parts.len() > ops::MAX_GRAPHICS_PARTS {
            return Err((
                "TooManyParts",
                format!("{} parts at one scale; the cap is {}", parts.len(), ops::MAX_GRAPHICS_PARTS),
            ));
        }
        scaled.push((scale, part_list(parts)?));
    }
    Ok(scaled)
}

/// Whether all an object shows comes from its lines and letters, which
/// `"mode": "replace"` leaves out. Fills, images, solids and block contents
/// are drawn on other ways.
fn drawn_by_lines(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Line(_)
            | EntityType::LwPolyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Polyline3D(_)
            | EntityType::Circle(_)
            | EntityType::Arc(_)
            | EntityType::Ellipse(_)
            | EntityType::Spline(_)
            | EntityType::Point(_)
            | EntityType::Text(_)
    )
}

fn point(value: &Value, name: &str) -> Result<Vector3, Refusal> {
    coordinates(value).ok_or_else(|| invalid(format!("{name:?} is a point [x, y, z]")))
}

/// `[x, y]` or `[x, y, z]`.
fn coordinates(value: &Value) -> Option<Vector3> {
    let list = value.as_array().filter(|list| matches!(list.len(), 2 | 3))?;
    let at = |i: usize| list.get(i).map_or(Some(0.0), Value::as_f64).filter(|v| v.is_finite());
    Some(Vector3::new(at(0)?, at(1)?, at(2)?))
}

type PartArgs = serde_json::Map<String, Value>;

fn point_arg(map: &PartArgs, key: &str) -> Result<Vector3, String> {
    map.get(key).and_then(coordinates).ok_or_else(|| format!("{key:?} is a point [x, y, z]"))
}

fn number_arg(map: &PartArgs, key: &str, default: Option<f64>) -> Result<f64, String> {
    match map.get(key) {
        None => default.ok_or_else(|| format!("{key:?} is missing")),
        Some(value) => {
            value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| format!("{key:?} is a number"))
        }
    }
}

fn positive_arg(map: &PartArgs, key: &str, default: Option<f64>) -> Result<f64, String> {
    number_arg(map, key, default)
        .and_then(|v| if v > 0.0 { Ok(v) } else { Err(format!("{key:?} is above zero")) })
}

fn points_arg(map: &PartArgs) -> Result<Vec<Vector3>, String> {
    let list = map.get("points").and_then(Value::as_array).ok_or("\"points\" is a list")?;
    if list.len() > ops::MAX_GRAPHICS_POINTS {
        return Err(format!("more than {} points", ops::MAX_GRAPHICS_POINTS));
    }
    list.iter()
        .map(|p| coordinates(p).ok_or_else(|| "a point is [x, y, z]".to_owned()))
        .collect()
}

/// One part as the entity that draws it.
fn part(value: &Value) -> Result<(EntityType, PartLook), String> {
    let map = value.as_object().ok_or("not a JSON object")?;
    let kind = map.get("kind").and_then(Value::as_str).ok_or("\"kind\" is missing")?;
    let known: &[&str] = match kind {
        "line" => &["a", "b", "lineweight"],
        "polyline" => &["points", "closed", "lineweight"],
        "circle" => &["center", "radius", "lineweight"],
        "arc" => &["center", "radius", "start_deg", "end_deg", "lineweight"],
        "fill" | "wipeout" => &["points"],
        "text" => &["at", "value", "height", "style", "rotation_deg", "anchor", "width_factor"],
        other => {
            return Err(format!(
                "unknown kind {other:?}; known: line, polyline, circle, arc, fill, wipeout, text"
            ))
        }
    };
    if let Some(key) =
        map.keys().find(|key| !["kind", "color"].contains(&key.as_str()) && !known.contains(&key.as_str()))
    {
        return Err(format!("{kind} takes no {key:?}"));
    }
    if kind == "wipeout" && map.contains_key("color") {
        return Err("a wipeout takes the background's colour, no \"color\"".to_owned());
    }
    let color = match map.get("color") {
        None => None,
        Some(index) => Some(
            index
                .as_u64()
                .and_then(|index| u8::try_from(index).ok())
                .filter(|index| *index > 0)
                .ok_or("\"color\" is a colour index, 1 to 255")?,
        ),
    };
    let line_weight = match map.get("lineweight") {
        None => None,
        Some(weight) => Some(
            serde_json::from_value(weight.clone())
                .map_err(|_| "a \"lineweight\" is millimetres or \"bylayer\"".to_owned())
                .and_then(|weight| {
                    super::drawing::lineweight_in(weight).map_err(|(_, message)| message)
                })?,
        ),
    };
    let look = PartLook { color, line_weight };
    let entity = match kind {
        "line" => EntityType::Line(Line::from_points(point_arg(map, "a")?, point_arg(map, "b")?)),
        "polyline" => polyline_part(map)?,
        "circle" => {
            let mut circle = Circle::new();
            circle.center = point_arg(map, "center")?;
            circle.radius = positive_arg(map, "radius", None)?;
            EntityType::Circle(circle)
        }
        "arc" => {
            let mut arc = Arc::new();
            arc.center = point_arg(map, "center")?;
            arc.radius = positive_arg(map, "radius", None)?;
            arc.start_angle = number_arg(map, "start_deg", None)?.to_radians();
            arc.end_angle = number_arg(map, "end_deg", None)?.to_radians();
            EntityType::Arc(arc)
        }
        "fill" => match points_arg(map)?.as_slice() {
            [a, b, c] => EntityType::Solid(Box::new(Solid::triangle(*a, *b, *c))),
            // Corners given round the edge; the entity stores them crosswise.
            [a, b, c, d] => EntityType::Solid(Box::new(Solid::new(*a, *b, *d, *c))),
            _ => return Err("a fill has three or four points".to_owned()),
        },
        "wipeout" => wipeout_part(map)?,
        _ => text_part(map)?,
    };
    Ok((entity, look))
}

fn polyline_part(map: &PartArgs) -> Result<EntityType, String> {
    let points = points_arg(map)?;
    if points.len() < 2 {
        return Err("a polyline has two points or more".to_owned());
    }
    let closed = match map.get("closed") {
        None => false,
        Some(value) => value.as_bool().ok_or("\"closed\" is true or false")?,
    };
    if points.iter().all(|p| p.z == points[0].z) {
        let mut line = LwPolyline::new();
        line.elevation = points[0].z;
        line.is_closed = closed;
        line.vertices =
            points.iter().map(|p| LwVertex::new(Vector2::new(p.x, p.y))).collect();
        Ok(EntityType::LwPolyline(line))
    } else {
        let mut line = Polyline3D::from_points(points);
        line.flags.closed = closed;
        Ok(EntityType::Polyline3D(Box::new(line)))
    }
}

fn wipeout_part(map: &PartArgs) -> Result<EntityType, String> {
    let points = points_arg(map)?;
    if points.len() > ops::MAX_GRAPHICS_MASK_POINTS {
        return Err(format!("more than {} points", ops::MAX_GRAPHICS_MASK_POINTS));
    }
    let level = points.first().map_or(0.0, |p| p.z);
    if points.iter().any(|p| p.z != level) {
        return Err("the points of a wipeout share one z".to_owned());
    }
    let outline: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
    let plane = crate::entities::curve::ocs_plane(Vector3::UNIT_Z, level);
    crate::modules::draw::draw::wipeout::make_poly_wipeout(&outline, plane)
        .ok_or_else(|| "a wipeout is a polygon that does not cross itself".to_owned())
}

fn text_part(map: &PartArgs) -> Result<EntityType, String> {
    let value = map.get("value").and_then(Value::as_str).ok_or("\"value\" is text")?;
    if value.chars().count() > ops::MAX_GRAPHICS_TEXT_CHARS {
        return Err(format!("more than {} characters", ops::MAX_GRAPHICS_TEXT_CHARS));
    }
    let mut text = Text::with_value(value, point_arg(map, "at")?);
    text.height = positive_arg(map, "height", None)?;
    text.width_factor = positive_arg(map, "width_factor", Some(1.0))?;
    text.rotation = number_arg(map, "rotation_deg", Some(0.0))?.to_radians();
    if let Some(style) = map.get("style") {
        text.style = style.as_str().ok_or("\"style\" is a text style's name")?.to_owned();
    }
    let anchor = map.get("anchor").map_or(Some("baseline_left"), Value::as_str);
    let (vertical, horizontal) = anchor
        .and_then(|name| name.split_once('_'))
        .ok_or("\"anchor\" is like \"middle_center\"")?;
    text.vertical_alignment = match vertical {
        "baseline" => TextVerticalAlignment::Baseline,
        "bottom" => TextVerticalAlignment::Bottom,
        "middle" => TextVerticalAlignment::Middle,
        "top" => TextVerticalAlignment::Top,
        other => return Err(format!("unknown anchor row {other:?}")),
    };
    text.horizontal_alignment = match horizontal {
        "left" => TextHorizontalAlignment::Left,
        "center" => TextHorizontalAlignment::Center,
        "right" => TextHorizontalAlignment::Right,
        other => return Err(format!("unknown anchor column {other:?}")),
    };
    text.alignment_point = Some(text.insertion_point);
    Ok(EntityType::Text(Box::new(text)))
}

#[cfg(test)]
#[path = "graphics_tests.rs"]
mod tests;
