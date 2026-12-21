//! The boundary of a solid for plugins (API v82): `solid.boundary@1`.
//!
//! A plugin that measures, unfolds or machines a solid needs its faces, what
//! surface each lies on and which faces meet at each edge. The op pages them
//! as plain numbers from the body the host holds, under the caller's read
//! grant, so no kernel type crosses to the plugin and nothing is written.
//! The shape of the rows is described at
//! [`ocs_plugin_api::ops::OP_SOLID_BOUNDARY`].

use glam::DVec3;
use ocs_plugin_api::ops::{
    OpItemOutcome, OpRequest, OpResponse, MAX_OP_JSON_BYTES, SOLID_BOUNDARY_MAX_LIMIT,
};
use ocs_solid::geometry::{point_on, quadric_of, OnSurface};
use ocs_solid::model::{edge_points, face_plane, face_sides, r, Brep};
use serde_json::{json, Value};

use super::grants::ReadBudget;
use super::ops::OpContext;
use super::reads::{
    applied_charged, expected_revision, field_error, named_grant, parse_handle, parsed_args,
    refused, serve_budgeted, unknown_key_errors,
};

/// Bytes of an answer kept for what stands beside its rows.
const ENVELOPE_BYTES: usize = 256;
/// The steps an edge without a named curve is sampled at.
const CURVE_STEPS: usize = 32;

/// Serves a well-formed `solid.boundary@1` request, under the caller's read
/// grant.
pub(crate) fn solid_boundary(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    // The bodies first: the read parts borrow the session.
    let mut bodies: Vec<(document::Handle, Option<Brep>)> = Vec::new();
    for item in &request.items {
        let named = parsed_args(&item.args_json)
            .ok()
            .and_then(|map| parse_handle(map.get("handle")?.as_str()?));
        if let Some(handle) = named {
            if !bodies.iter().any(|(known, _)| *known == handle) {
                bodies.push((handle, context.session.solid_body(handle)));
            }
        }
    }
    let (document, revision, grants, generation) = context.session.read_parts();
    let mut budget = ReadBudget::new(context.plugin_id, generation, grants);
    serve_budgeted(
        document,
        revision,
        &mut budget,
        request,
        |document, revision, budget, args| boundary_item(document, revision, budget, &bodies, args),
    )
}

/// The verdict on one item: a page of the faces or of the edges.
fn boundary_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    bodies: &[(document::Handle, Option<Brep>)],
    args_json: &str,
) -> OpItemOutcome {
    let map = match parsed_args(args_json) {
        Ok(map) => map,
        Err(outcome) => return outcome,
    };
    let unknown = unknown_key_errors(
        &map,
        &["handle", "collection", "range", "expected_rev", "grant_id"],
    );
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "boundary takes no argument keys but \"handle\", \"collection\", \"range\", \
             \"expected_rev\" and \"grant_id\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
    let Some(handle) = map
        .get("handle")
        .and_then(Value::as_str)
        .and_then(parse_handle)
    else {
        return invalid(
            "/handle",
            "InvalidHandle",
            "boundary takes \"handle\" as hexadecimal handle text",
        );
    };
    if let Some(outcome) = expected_revision(&map, revision) {
        return outcome;
    }
    let faces = match map.get("collection").and_then(Value::as_str) {
        Some("faces") => true,
        Some("edges") => false,
        _ => {
            return invalid(
                "/collection",
                "InvalidCollection",
                "boundary takes \"collection\" as \"faces\" or \"edges\"",
            )
        }
    };
    let Some((first, limit)) = range(map.get("range")) else {
        return invalid(
            "/range",
            "InvalidRange",
            &format!(
                "boundary takes \"range\" as {{\"first\":row,\"limit\":rows}} with a limit of 1 \
                 to {SOLID_BOUNDARY_MAX_LIMIT}"
            ),
        );
    };
    if document.get_entity(handle).is_none() {
        return refused("UnknownHandle", "the handle names no entity", Vec::new());
    }
    let Some(body) = bodies
        .iter()
        .find(|(known, _)| *known == handle)
        .and_then(|(_, body)| body.as_ref())
    else {
        return refused(
            "NotASolid",
            "the entity is no 3D solid or surface with a readable body",
            Vec::new(),
        );
    };

    let count = if faces {
        body.faces.len()
    } else {
        body.edges.len()
    };
    let sides = face_sides(body);
    let mut rows = Vec::new();
    let mut bytes = ENVELOPE_BYTES;
    let mut next = first.min(count);
    while next < count && rows.len() < limit {
        let row = if faces {
            face_row(body, next, &sides)
        } else {
            edge_row(body, next, &sides)
        };
        bytes += row.to_string().len() + 1;
        // A row too large for an answer of its own is refused below by the byte cap.
        if bytes > MAX_OP_JSON_BYTES && !rows.is_empty() {
            break;
        }
        rows.push(row);
        next += 1;
    }
    let examined = rows.len().max(1) as u64;
    applied_charged(
        budget,
        &grant_id,
        examined,
        json!({
            "rev": revision,
            "faces": body.faces.len(),
            "edges": body.edges.len(),
            "rows": rows,
            "next": (next < count).then_some(next),
        }),
    )
}

/// The refusal of an ill-formed argument.
fn invalid(path: &str, code: &str, message: &str) -> OpItemOutcome {
    refused(
        "InvalidRequest",
        message,
        vec![field_error(path, code, message)],
    )
}

/// The first row and the row limit of a `range`; `None` when it is malformed.
fn range(value: Option<&Value>) -> Option<(usize, usize)> {
    let most = u64::from(SOLID_BOUNDARY_MAX_LIMIT);
    let Some(value) = value else {
        return Some((0, most as usize));
    };
    let map = value.as_object()?;
    if map.keys().any(|key| key != "first" && key != "limit") {
        return None;
    }
    let number = |key: &str, default: u64| map.get(key).map_or(Some(default), Value::as_u64);
    let limit = number("limit", most).filter(|limit| (1..=most).contains(limit))?;
    Some((usize::try_from(number("first", 0)?).ok()?, limit as usize))
}

fn face_row(body: &Brep, index: usize, sides: &[bool]) -> Value {
    let face = &body.faces[index];
    let loops: Vec<usize> = face
        .loops
        .iter()
        .map(|ring| match ring {
            r::Loop::Edges { edges } => edges.len(),
            r::Loop::Vertex { .. } => 0,
        })
        .collect();
    let surface = surface_value(body, index, sides.get(index).copied().unwrap_or(true));
    json!({ "index": index, "surface": surface, "loops": loops })
}

/// A frame's third axis.
fn axis_of(frame: &r::Frame) -> DVec3 {
    DVec3::from_array(frame.x_axis)
        .cross(DVec3::from_array(frame.y_axis))
        .normalize_or_zero()
}

/// What surface a face lies on; `forward` as the face's shell uses it.
fn surface_value(body: &Brep, index: usize, forward: bool) -> Value {
    let other = json!({ "kind": "other" });
    if let Some((origin, normal)) = face_plane(body, index as u32) {
        return json!({ "kind": "plane", "origin": origin, "normal": normal });
    }
    let face = &body.faces[index];
    // A point of the surface and the normal out of the material there.
    let [[u0, u1], [v0, v1]] = face.domain;
    let middle = [0.5 * (u0 + u1), 0.5 * (v0 + v1)];
    let Some((point, normal)) = OnSurface::of(face.parameters()).and_then(|on| {
        let normal = DVec3::from_array(on.normal(middle)?);
        let point = DVec3::from_array(on.point(middle)?);
        Some((point, if forward { normal } else { -normal }))
    }) else {
        return other;
    };
    // Whether the material lies towards `inner`, the axis or centre the surface goes round.
    let convex = |inner: DVec3| (point - inner).dot(normal) > 0.0;
    let foot = |origin: DVec3, axis: DVec3| origin + axis * (point - origin).dot(axis);
    let recognised = quadric_of(&face.surface, face.domain);
    match recognised.as_ref().unwrap_or(&face.surface) {
        r::Surface::Cylinder { frame, radius } => {
            let axis = axis_of(frame);
            json!({
                "kind": "cylinder",
                "origin": frame.origin,
                "axis": axis.to_array(),
                "radius": radius,
                "convex": convex(foot(DVec3::from_array(frame.origin), axis)),
            })
        }
        r::Surface::Cone {
            frame,
            radius_at_origin,
            half_angle,
        } => {
            let axis = axis_of(frame);
            json!({
                "kind": "cone",
                "origin": frame.origin,
                "axis": axis.to_array(),
                "radius": radius_at_origin,
                "half_angle": half_angle,
                "convex": convex(foot(DVec3::from_array(frame.origin), axis)),
            })
        }
        r::Surface::Sphere {
            frame: r::Frame { origin: center, .. },
            radius,
        }
        | r::Surface::BallPatch { center, radius } => json!({
            "kind": "sphere",
            "center": center,
            "radius": radius,
            "convex": convex(DVec3::from_array(*center)),
        }),
        r::Surface::Torus {
            frame,
            major_radius,
            minor_radius,
            ..
        } => {
            let axis = axis_of(frame);
            let center = DVec3::from_array(frame.origin);
            let out = (point - foot(center, axis)).normalize_or_zero();
            json!({
                "kind": "torus",
                "center": frame.origin,
                "axis": axis.to_array(),
                "major_radius": major_radius,
                "minor_radius": minor_radius,
                "convex": convex(center + out * *major_radius),
            })
        }
        _ => other,
    }
}

fn edge_row(body: &Brep, index: usize, sides: &[bool]) -> Value {
    let edge = &body.edges[index];
    let vertex = |k: usize| {
        body.vertices
            .get(edge.vertices[k] as usize)
            .map(|v| v.point)
    };
    let mid = point_on(
        edge.parameters(),
        0.5 * (edge.interval[0] + edge.interval[1]),
    );
    let curve = match &edge.curve {
        r::Curve::Line { .. } => json!({ "kind": "line" }),
        r::Curve::Circle { frame, radius } => json!({
            "kind": "circle",
            "center": frame.origin,
            "axis": axis_of(frame).to_array(),
            "radius": radius,
            "mid": mid,
        }),
        r::Curve::Ellipse { frame, radii } => json!({
            "kind": "ellipse",
            "center": frame.origin,
            "major": (DVec3::from_array(frame.x_axis) * radii[0]).to_array(),
            "minor": (DVec3::from_array(frame.y_axis) * radii[1]).to_array(),
            "mid": mid,
        }),
        _ => json!({
            "kind": "other",
            "points": edge_points(body, index as u32, CURVE_STEPS),
        }),
    };
    let uses: Vec<Value> = edge
        .uses
        .iter()
        .filter_map(|at| {
            let ring = body
                .faces
                .get(at.face as usize)?
                .loops
                .get(at.r#loop as usize)?;
            let r::Loop::Edges { edges } = ring else {
                return None;
            };
            let forward = edges.get(at.position as usize)?.forward;
            let position = at.position as usize;
            // The record's loops run as seen from the surface's own normal; a face used the
            // other way round is seen from behind it, where they run backwards.
            let outside = sides.get(at.face as usize).copied().unwrap_or(true);
            let (position, forward) = if outside {
                (position, forward)
            } else {
                (edges.len() - 1 - position, !forward)
            };
            Some(json!({
                "face": at.face,
                "loop": at.r#loop,
                "position": position,
                "forward": forward,
            }))
        })
        .collect();
    json!({
        "index": index,
        "curve": curve,
        "start": vertex(0),
        "end": vertex(1),
        "uses": uses,
    })
}

#[cfg(test)]
#[path = "solid_boundary_tests.rs"]
mod tests;
