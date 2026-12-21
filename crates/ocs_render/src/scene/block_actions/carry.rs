//! Distance and Point parameters that a Rotate action selects ride along
//! with it.
//!
//! A reference keeps such a parameter's frame where it shows: rotated with
//! the geometry, so its grips sit on the rotated objects. Its own actions
//! (a Stretch, say) work in the unrotated definition frame and run before
//! the Rotate, which then turns their result. Evaluation therefore turns the
//! stored frame back by the current rotation first (`unwind`) and turns the
//! evaluated frame forward by the new rotation after (`wind`).
use super::instance::ParameterFrame;
use super::*;
use std::collections::BTreeMap;

pub struct Carrier {
    action: Handle,
    rotation: Parameter,
    carried: Vec<Parameter>,
}

/// Rotate actions whose selection holds a Linear, Polar or Point parameter.
pub(super) fn carriers(
    doc: &Document,
    definition: Handle,
    parameters: &[Parameter],
) -> Vec<Carrier> {
    actions(doc, definition)
        .into_iter()
        .filter(|(_, _, kind, _)| *kind == Kind::Rotate)
        .filter_map(|(action, binding, _, id)| {
            let rotation = parameters
                .iter()
                .find(|p| p.id == id && p.rotation)?
                .clone();
            let carried = carried(parameters, binding, &rotation);
            (!carried.is_empty()).then_some(Carrier {
                action,
                rotation,
                carried,
            })
        })
        .collect()
}

fn carried(
    parameters: &[Parameter],
    binding: &BlockAction,
    rotation: &Parameter,
) -> Vec<Parameter> {
    parameters
        .iter()
        .filter(|p| {
            (p.linear || p.polar || p.point)
                && p.handle != rotation.handle
                && binding.dependencies.contains(&p.handle)
        })
        .cloned()
        .collect()
}

/// Whether a Rotate action carries one of its targets' parameters, so it
/// has to run after that parameter's own actions.
pub(super) fn carries_parameter_of(
    parameters: &[Parameter],
    rotate: &BlockAction,
    rotate_id: i32,
    other_id: i32,
) -> bool {
    parameters
        .iter()
        .find(|p| p.id == rotate_id && p.rotation)
        .is_some_and(|rotation| {
            carried(parameters, rotate, rotation)
                .iter()
                .any(|p| p.id == other_id)
        })
}

/// The pivot and angle a rotation frame turns its targets by.
fn turn(
    doc: &Document,
    carrier: &Carrier,
    frame: ParameterFrame,
) -> Result<(DVec3, f64), &'static str> {
    let base =
        options::base(doc, carrier.action).ok_or("The Rotate action base is unavailable.")?;
    let pivot = options::pivot(base, frame.base)?;
    let (now, defined) = (
        frame.end - frame.base,
        carrier.rotation.end - carrier.rotation.base,
    );
    Ok((pivot, now.y.atan2(now.x) - defined.y.atan2(defined.x)))
}

fn rotate(point: DVec3, (pivot, angle): (DVec3, f64)) -> DVec3 {
    let (sine, cosine) = angle.sin_cos();
    let d = point - pivot;
    pivot + DVec3::new(d.x * cosine - d.y * sine, d.x * sine + d.y * cosine, d.z)
}

fn turned(frame: ParameterFrame, turn: (DVec3, f64)) -> ParameterFrame {
    ParameterFrame {
        base: rotate(frame.base, turn),
        end: rotate(frame.end, turn),
    }
}

/// A Point parameter's base is its definition's: only its position turns.
fn turned_parameter(p: &Parameter, frame: ParameterFrame, turn: (DVec3, f64)) -> ParameterFrame {
    if p.point {
        ParameterFrame {
            base: frame.base,
            end: rotate(frame.end, turn),
        }
    } else {
        turned(frame, turn)
    }
}

fn inverse((pivot, angle): (DVec3, f64)) -> (DVec3, f64) {
    (pivot, -angle)
}

/// Turns the shown frames of carried parameters back into the definition
/// frame, by the rotation in `frames`.
pub(super) fn unwind(
    doc: &Document,
    carriers: &[Carrier],
    frames: &mut BTreeMap<Handle, ParameterFrame>,
) -> Result<(), &'static str> {
    for carrier in carriers {
        let Some(rotation) = frames.get(&carrier.rotation.handle).copied() else {
            continue;
        };
        let back = inverse(turn(doc, carrier, rotation)?);
        for p in &carrier.carried {
            if let Some(frame) = frames.get_mut(&p.handle) {
                *frame = turned_parameter(p, *frame, back);
            }
        }
    }
    Ok(())
}

/// A point given where a carried parameter shows, in its unrotated frame.
pub(super) fn unwind_point(
    doc: &Document,
    carriers: &[Carrier],
    frames: &BTreeMap<Handle, ParameterFrame>,
    parameter: Handle,
    point: DVec3,
) -> Result<DVec3, &'static str> {
    for carrier in carriers {
        if !carrier.carried.iter().any(|p| p.handle == parameter) {
            continue;
        }
        if let Some(rotation) = frames.get(&carrier.rotation.handle) {
            return Ok(rotate(point, inverse(turn(doc, carrier, *rotation)?)));
        }
    }
    Ok(point)
}

/// The shown frames of carried parameters: their evaluated frames turned by
/// the evaluated rotation.
pub(super) fn wind(
    doc: &Document,
    carriers: &[Carrier],
    evaluated: impl Fn(&Parameter) -> Option<ParameterFrame>,
) -> Result<Vec<(Parameter, ParameterFrame)>, &'static str> {
    let mut shown = Vec::new();
    for carrier in carriers {
        let Some(rotation) = evaluated(&carrier.rotation) else {
            continue;
        };
        let forward = turn(doc, carrier, rotation)?;
        for p in &carrier.carried {
            if let Some(frame) = evaluated(p) {
                shown.push((p.clone(), turned_parameter(p, frame, forward)));
            }
        }
    }
    Ok(shown)
}

/// Whether a parameter is carried by some Rotate action.
pub(super) fn is_carried(carriers: &[Carrier], parameter: Handle) -> bool {
    carriers
        .iter()
        .any(|c| c.carried.iter().any(|p| p.handle == parameter))
}

/// The pivot and angle the current rotation turns a carried parameter by,
/// with `rotation_frame` giving the rotation parameter's stored frame.
pub(super) fn turn_of(
    doc: &Document,
    definition: Handle,
    parameters: &[Parameter],
    parameter: Handle,
    rotation_frame: impl Fn(&Parameter) -> Result<ParameterFrame, &'static str>,
) -> Result<Option<(DVec3, f64)>, &'static str> {
    for carrier in carriers(doc, definition, parameters) {
        if carrier.carried.iter().any(|c| c.handle == parameter) {
            let frame = rotation_frame(&carrier.rotation)?;
            return turn(doc, &carrier, frame).map(Some);
        }
    }
    Ok(None)
}

/// A carried Linear frame as it shows. Earlier builds stored it unturned,
/// along its definition, while the rotation stood elsewhere; such a frame
/// is turned by the rotation. A Linear frame keeps its definition's
/// direction otherwise, so the two cannot be confused.
pub(super) fn shown(p: &Parameter, stored: ParameterFrame, turn: (DVec3, f64)) -> ParameterFrame {
    let direction = |base: DVec3, end: DVec3| {
        let d = end - base;
        (d.length() > 1e-12).then(|| d.y.atan2(d.x))
    };
    let apart = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(std::f64::consts::TAU);
        d.min(std::f64::consts::TAU - d)
    };
    match (direction(stored.base, stored.end), direction(p.base, p.end)) {
        (Some(now), Some(defined)) if apart(now, defined) < 1e-6 && apart(turn.1, 0.0) > 1e-6 => {
            turned(stored, turn)
        }
        _ => stored,
    }
}
