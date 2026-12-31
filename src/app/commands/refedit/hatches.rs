//! A translated hatch need not change its boundary representation.
//! In particular, keep the original polyline bulges and clockwise arcs.
use document::entities::hatch::BoundaryEdge;
use document::types::{Matrix3, Transform, Vector2, Vector3};
use document::{Entity, EntityType};

fn anchor(edge: &BoundaryEdge) -> Option<Vector2> {
    Some(match edge {
        BoundaryEdge::Polyline(p) => {
            let v = p.vertices.first()?;
            Vector2::new(v.x, v.y)
        }
        BoundaryEdge::Line(e) => e.start,
        BoundaryEdge::CircularArc(e) => e.center,
        BoundaryEdge::EllipticArc(e) => e.center,
        _ => return None,
    })
}

/// Infer a translation from one point, then verify every edge, including
/// the islands. A changed vertex or arc must survive check-in.
pub(super) fn translated_paths(
    edited: &EntityType,
    original: Option<(&EntityType, &EntityType)>,
    inverse: &Transform,
) -> Option<Vec<document::entities::BoundaryPath>> {
    let (EntityType::Hatch(source), EntityType::Hatch(initial)) = original? else {
        return None;
    };
    let EntityType::Hatch(now) = edited else {
        return None;
    };
    if initial.normal != now.normal || initial.paths.len() != now.paths.len() {
        return None;
    }
    let at = |h: &document::entities::Hatch| anchor(h.paths.first()?.edges.first()?);
    let offset = at(now)? - at(initial)?;
    let delta = Matrix3::arbitrary_axis(initial.normal)
        * Vector3::new(offset.x, offset.y, now.elevation - initial.elevation);
    let mut moved = initial.clone();
    moved.translate(delta);
    if moved.paths != now.paths {
        return None;
    }
    let mut local = source.clone();
    local.translate(inverse.apply_rotation(delta));
    Some(local.paths)
}

/// Restore local bulges only for a loop still matching its live outline.
/// Other loops, including holes edited separately, keep their own geometry.
pub(super) fn checkin(
    scene: &crate::scene::Scene,
    entity: &mut EntityType,
    original: Option<(&EntityType, &EntityType)>,
    inverse: &Transform,
) {
    let translated = translated_paths(entity, original, inverse);
    let mut regenerated = Vec::new();
    if let EntityType::Hatch(hatch) = &*entity {
        if hatch.is_associative && translated.is_none() {
            for (i, path) in hatch.paths.iter().enumerate() {
                if let Some((Some(outline), placed)) = scene.refedit_polyline_boundary(
                    &path.boundary_handles,
                    hatch.normal,
                    hatch.elevation,
                ) {
                    if path.edges == placed {
                        regenerated.push((i, outline));
                    }
                }
            }
        }
    }
    super::axes::transform(entity, inverse);
    if let EntityType::Hatch(hatch) = entity {
        if let Some(paths) = translated {
            hatch.paths = paths;
        }
        for (i, outline) in regenerated {
            let path = &mut hatch.paths[i];
            path.edges = vec![BoundaryEdge::Polyline(outline)];
            path.flags.set_polyline(true);
        }
    }
}

/// A working hatch can be rebuilt from the definition (unchanged geometry)
/// or from the working set (new or modified geometry). Resolve both identities
/// before the clipboard kernel assigns the final DWG handles.
pub(super) fn relink(
    scene: &mut crate::scene::Scene,
    session: &super::RefEditSession,
    saved: Option<&[(document::Handle, document::Handle)]>,
) {
    let doc = &mut scene.session.document;
    let checked_out = session
        .extracted
        .iter()
        .copied()
        .zip(session.temp_handles.iter().copied());
    let mut links = rustc_hash::FxHashMap::default();
    let mut hatches = Vec::new();
    let record = |(old, new)| {
        if matches!(doc.get_entity(new), Some(EntityType::Hatch(h)) if h.is_associative) {
            hatches.push(new);
        }
        links.insert(old, new);
    };
    if let Some(saved) = saved {
        saved.iter().copied().for_each(record);
        for (original, working) in checked_out {
            if let Some(&next) = links.get(&working) {
                links.insert(original, next);
            }
        }
    } else {
        checked_out.for_each(record);
    }
    if !hatches.is_empty() {
        crate::io::xref::remap_hatch_links(doc, &hatches, &links, false);
        scene.invalidate_hatch_sources();
    }
}
