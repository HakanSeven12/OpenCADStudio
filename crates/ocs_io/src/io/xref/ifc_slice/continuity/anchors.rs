//! Bounded OCS line-anchor policy; entity correspondence alone is insufficient.
// SPDX-License-Identifier: GPL-3.0-or-later
use document::{objects::AssocDimensionReference, Handle};
use std::collections::{HashMap, HashSet};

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
        _ => false,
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
