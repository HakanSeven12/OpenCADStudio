//! Separate geometric targets from the driving parameter's native grip links.
use super::*;

/// Visibility, lookup and alignment grips, the alignment and visibility
/// parameters, and other actions carry no frame another parameter
/// reads: a selection that sweeps them in only keeps the link.
fn is_bookkeeping(doc: &Document, handle: Handle) -> bool {
    match doc.objects.get(&handle) {
        Some(ObjectType::BlockVisibilityParameter(_)) => true,
        Some(ObjectType::DynamicBlock(o)) => {
            matches!(
                o.data,
                DynamicBlockData::VisibilityGrip(_)
                    | DynamicBlockData::LookupGrip(_)
                    | DynamicBlockData::LookupParameter(_)
                    | DynamicBlockData::LookupAction(_)
                    | DynamicBlockData::AlignmentGrip(_)
                    | DynamicBlockData::AlignmentParameter(_)
                    | DynamicBlockData::MoveAction(_)
                    | DynamicBlockData::StretchAction(_)
                    | DynamicBlockData::PolarStretchAction(_)
                    | DynamicBlockData::FlipAction(_)
                    | DynamicBlockData::ArrayAction(_)
                    | DynamicBlockData::RotateAction(_)
                    | DynamicBlockData::ScaleAction(_)
            )
        }
        _ => false,
    }
}

/// Whether a parameter or grip lies exactly on the axis of a Flip parameter.
fn lies_on_flip_axis(
    doc: &Document,
    definition: Handle,
    parameter_id: i32,
    handle: Handle,
) -> bool {
    parameters(doc, definition, Kind::Flip)
        .into_iter()
        .find(|p| p.id == parameter_id)
        .is_some_and(|axis| {
            let dir = axis.end - axis.base;
            let len = dir.length();
            if len <= 1e-12 {
                return false;
            }
            let on_line = |pt: glam::DVec3| {
                ((pt.x - axis.base.x) * dir.y - (pt.y - axis.base.y) * dir.x).abs()
                    / len
                    <= 1e-7
            };
            all_parameters(doc, definition).iter().any(|p| {
                let frame_on_axis = on_line(p.base) && on_line(p.end);
                if p.handle == handle {
                    frame_on_axis
                } else if p.grip == handle {
                    frame_on_axis
                        && super::super::block_grips::config::locations(
                            doc,
                            definition,
                            p.handle,
                        )
                        .map(|locs| {
                            locs.iter()
                                .filter(|g| g.handle == handle)
                                .all(|g| on_line(super::v(g.point)))
                        })
                        .unwrap_or(false)
                } else {
                    false
                }
            })
        })
}

pub(super) fn geometry(
    doc: &Document,
    definition: Handle,
    kind: Kind,
    parameter_id: i32,
    dependencies: &[Handle],
) -> Result<Vec<Handle>, &'static str> {
    let mut geometric = Vec::new();
    let mut grips = None;
    for handle in dependencies {
        if let Some(entity) = doc.get_entity(*handle) {
            if entity.common().owner_handle != definition || !supported_for(kind, entity) {
                return Err("Select supported action targets belonging to this block.");
            }
            geometric.push(*handle);
            continue;
        }
        if !doc.objects.contains_key(handle) {
            return Err("An action target is unavailable.");
        }
        // The base point parameter only places the insertion grip; the
        // geometry an action moves does not depend on it.
        if super::super::block_basepoint::parameter(doc, definition)
            .is_some_and(|(basepoint, _)| basepoint == *handle)
        {
            continue;
        }
        let grips = match &mut grips {
            Some(grips) => grips,
            none => {
                let parameter = parameters(doc, definition, kind)
                    .into_iter()
                    .find(|p| p.id == parameter_id)
                    .ok_or("An action has an unsupported parameter binding.")?;
                none.insert(
                    super::super::block_grips::config::locations(doc, definition, parameter.handle)?
                        .into_iter()
                        .map(|grip| grip.handle)
                        .collect::<std::collections::BTreeSet<_>>(),
                )
            }
        };
        if kind == Kind::Move
            && chains::frame_target(doc, definition, parameter_id, *handle).is_some()
        {
            continue;
        }
        if grips.contains(handle) {
            continue;
        }
        if is_bookkeeping(doc, *handle) {
            continue;
        }
        // Flip-linked parameters need frame transport; silently treating them
        // as bookkeeping would leave later grips and edits in the old frame.
        // The exception is a parameter (or grip) lying exactly on the flip
        // axis: reflecting it is the identity, so skipping it cannot stale
        // its frame. Managed flips never reach here (their dependencies are
        // filtered to entities by the caller).
        if kind == Kind::Flip {
            let on_axis = lies_on_flip_axis(doc, definition, parameter_id, *handle);
            if on_axis {
                continue;
            }
            return Err("This action targets another parameter or an unsupported native object.");
        }
        let all_params = all_parameters(doc, definition);
        let is_block_param_or_grip = all_params.iter().any(|p| {
            // Move links to Linear parameters and their grips were taken as
            // frame transport above; anything else Linear would drop a move.
            !(kind == Kind::Move && p.linear)
                && (p.handle == *handle
                    || p.grip == *handle
                    || super::super::block_grips::config::locations(doc, definition, p.handle)
                        .map(|locs| locs.iter().any(|g| g.handle == *handle))
                        .unwrap_or(false))
        });
        if is_block_param_or_grip {
            continue;
        }
        return Err("This action targets another parameter or an unsupported native object.");
        // The current per-reference parameter frame already determines its own
        // grips. Keep the native link without transforming definition objects.
    }
    // An associative Hatch follows its boundary objects: when a stretched
    // boundary is a dependency here, the hatch is a stretch target too,
    // even when the action lists only the boundary itself.
    if kind == Kind::Stretch {
        for member in authoring::members(doc, definition) {
            if geometric.contains(&member) {
                continue;
            }
            let follows = matches!(
                doc.get_entity(member),
                Some(EntityType::Hatch(hatch))
                    if hatch.paths.iter().any(|path| {
                        path.boundary_handles
                            .iter()
                            .any(|handle| geometric.contains(handle))
                    })
            );
            if follows {
                geometric.push(member);
            }
        }
    }
    Ok(geometric)
}

pub(super) fn action_mut(data: &mut DynamicBlockData) -> Option<&mut BlockAction> {
    Some(match data {
        DynamicBlockData::MoveAction(a) => &mut a.action,
        DynamicBlockData::StretchAction(a) => &mut a.action,
        DynamicBlockData::PolarStretchAction(a) => &mut a.action,
        DynamicBlockData::FlipAction(a) => &mut a.action,
        DynamicBlockData::ArrayAction(a) => &mut a.action,
        DynamicBlockData::RotateAction(a) | DynamicBlockData::ScaleAction(a) => {
            &mut a.action.action
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
