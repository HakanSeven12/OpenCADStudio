//! Bounded OCS line-anchor policy; entity correspondence alone is insufficient.
// SPDX-License-Identifier: GPL-3.0-or-later
use bim_drawing::compare::{LineEnd, PointSnap};
use document::{objects::AssocDimensionReference, Handle};
use std::collections::{HashMap, HashSet};

// OCS's named osnap modes and first-edge marker for a straight line.
const NEAR: u8 = 10;

/// Matches the inspected OCS ObjectARX osnap encoding. This deliberately does
/// not import the renderer or claim support for its other feature resolvers.
pub fn supported(reference: &AssocDimensionReference) -> bool {
    if reference.class_name != "AcDbOsnapPointRef"
        || reference.has_last_point_reference
        || !reference.intersection_objects.is_empty()
        || !reference.intersection_xref_paths.is_empty()
        || !reference.osnap_distance.is_finite()
    {
        return false;
    }
    match (
        reference.osnap_type,
        reference.main_subent_type,
        reference.main_gs_marker,
    ) {
        // Native line start/end are explicit vertex markers, not parameters.
        (1, 1, 0 | 1) => reference.osnap_distance == 0.,
        // Imported line edge: first edge, parameter at a geometrical end.
        (1, 2, 1) => {
            reference.osnap_distance.abs() < 1e-9 || (reference.osnap_distance - 1.).abs() < 1e-9
        }
        // Native line midpoint; no polyline segment inference.
        (2, 1, 0) => reference.osnap_distance == 0.5,
        (NEAR, 2, 1) => (0. ..=1.).contains(&reference.osnap_distance),
        _ => false,
    }
}

pub fn point_query(
    reference: &AssocDimensionReference,
    [a, b]: [[f64; 2]; 2],
) -> Option<(PointSnap, [f64; 2])> {
    if !supported(reference) {
        return None;
    }
    let (snap, t) = match reference.osnap_type {
        2 => (PointSnap::Midpoint, 0.5),
        NEAR => (PointSnap::OnLine, reference.osnap_distance),
        _ if reference.main_subent_type == 2 && reference.osnap_distance > 0.5
            || reference.main_subent_type == 1 && reference.main_gs_marker == 1 =>
        {
            (PointSnap::Endpoint(LineEnd::End), 1.)
        }
        _ => (PointSnap::Endpoint(LineEnd::Start), 0.),
    };
    Some((snap, interpolate([a, b], t)))
}

fn interpolate([a, b]: [[f64; 2]; 2], t: f64) -> [f64; 2] {
    std::array::from_fn(|i| (b[i] - a[i]).mul_add(t, a[i]))
}

/// Store the snap on the new CAD stroke. The core can prove a section point
/// inside a consolidated stroke, which OCS encodes as a line parameter.
pub fn encode_point(
    reference: &mut AssocDimensionReference,
    snap: PointSnap,
    ends: [[f64; 2]; 2],
    point: [f64; 2],
    tolerance: f64,
) -> Option<[f64; 2]> {
    let near = |p: [f64; 2]| (p[0] - point[0]).hypot(p[1] - point[1]) <= tolerance;
    if snap == PointSnap::Midpoint {
        let middle = interpolate(ends, 0.5);
        return near(middle).then_some(middle);
    }
    match (near(ends[0]), near(ends[1])) {
        (true, false) | (false, true) => {
            let end = usize::from(near(ends[1]));
            reference.osnap_type = 1;
            reference.main_subent_type = 1;
            reference.main_gs_marker = end as i32;
            reference.osnap_distance = 0.;
            Some(ends[end])
        }
        (false, false) => {
            let d = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
            let t = ((point[0] - ends[0][0]) * d[0] + (point[1] - ends[0][1]) * d[1])
                / (d[0] * d[0] + d[1] * d[1]);
            if !(0. ..=1.).contains(&t) || !near(interpolate(ends, t)) {
                return None;
            }
            reference.osnap_type = NEAR;
            reference.main_subent_type = 2;
            reference.main_gs_marker = 1;
            reference.osnap_distance = t;
            Some(interpolate(ends, t))
        }
        (true, true) => None,
    }
}

/// Relink only a direct source line under the target XREF INSERT. All failure
/// paths retain the stored paths, feature fields and last displayed point.
/// Host callers validate the live INSERT chain and actual line entity, and
/// attach the association reactor after a successful link.
pub fn link_supported_reference(
    reference: &mut AssocDimensionReference,
    inserts: &HashSet<Handle>,
    copies: &HashMap<Handle, Handle>,
) -> bool {
    if !supported(reference)
        || reference.xref_paths.len() != 1
        || !reference.xrefs.last().is_some_and(|h| inserts.contains(h))
    {
        return false;
    }
    let Ok(source) = u64::from_str_radix(reference.xref_paths[0].trim(), 16) else {
        return false;
    };
    let Some(&copy) = copies.get(&Handle::new(source)) else {
        return false;
    };
    if source == 0 || copy.is_null() {
        return false;
    }
    reference.xrefs.push(copy);
    reference.xref_paths.clear();
    true
}
