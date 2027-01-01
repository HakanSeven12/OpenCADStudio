//! Which of several snaps wins: tiers, priorities, and the hold on the marker
//! already shown.

use super::*;

/// Selection priority for an object snap — lower wins. Discrete snaps that
/// land on a specific feature (Endpoint, Midpoint, Center, …) outrank the
/// "continuous" snaps (Tangent, Nearest, Extension) that can sit anywhere
/// along the geometry, so enabling a continuous snap can't suppress the
/// discrete ones the user also turned on. Mirrors the usual CAD running-osnap
/// precedence. See #118.
/// Priority TIER for candidate selection. All discrete point snaps
/// (Endpoint … Insertion) share one tier so the cursor's nearest feature wins
/// among them — a circle's Center must not mask its Quadrants just by rank
/// (#420). Continuous snaps keep their individual lower tiers, preserving the
/// #118 guarantee that they never suppress a discrete snap in the aperture.
///
/// Perpendicular is a point snap too: it is only offered from a base point,
/// as the feet seen from it, so it ranks by distance with the others. In the
/// continuous tiers the rim-hover Center (tier 1) hid a foot sitting right
/// under the cursor on any circle or arc (#1914), as it once did Tangent.
pub fn snap_tier(t: SnapType) -> u8 {
    match t {
        SnapType::Endpoint
        | SnapType::Perpendicular
        | SnapType::Intersection
        | SnapType::ApparentIntersection
        | SnapType::Midpoint
        | SnapType::Center
        | SnapType::GeometricCenter
        | SnapType::Node
        | SnapType::Quadrant
        | SnapType::Insertion
        // Solid B-rep snaps are discrete like the 2D ones above.
        | SnapType::Vertex
        | SnapType::EdgeMidpoint
        | SnapType::FaceCenter
        | SnapType::Knot => 0,
        // The face-continuous modes slot alongside their 2D analogues —
        // without these arms the sub-priority fallback would rank them
        // below Grid.
        SnapType::FacePerpendicular => 9,
        // A cloud has points nearly everywhere: like Nearest, they give way to
        // the points of objects.
        SnapType::NearestFace | SnapType::CloudNode => 13,
        other => snap_priority(other),
    }
}

/// Maximum distance advantage (screen pixels) a competing point may have
/// while the user's currently acquired, still-valid point remains selected.
/// This is *not* an additional capture radius and introduces no dwell delay.
const SNAP_HOLD_MARGIN_PX: f32 = 5.0;

/// The old point must be rediscovered from this frame's actual geometry.
/// In particular, a Nearest/Extension (cursor-dependent) point cannot be held.
pub(super) fn same_discrete_snap(old: SnapResult, world: DVec3, kind: SnapType) -> bool {
    snap_tier(kind) == 0
        && !kind.is_3d()
        && old.snap_type == kind
        && (old.world - world).length_squared() <= 1e-12
}

pub(super) fn keep_stable_snap(
    best: Option<SnapResult>,
    retained: Option<(SnapResult, f32)>,
    cursor: Point,
) -> Option<SnapResult> {
    let (Some(challenger), Some((incumbent, distance2))) = (best, retained) else {
        return best;
    };
    // Higher-priority modes (e.g. any discrete point over Nearest) always
    // win immediately. A prior point must remain within the normal aperture;
    // it is never artificially extended by the hold margin.
    if snap_tier(challenger.snap_type) != snap_tier(incumbent.snap_type) {
        return Some(challenger);
    }
    let challenger_d2 = dist2(challenger.screen, cursor);
    if distance2.sqrt() <= challenger_d2.sqrt() + SNAP_HOLD_MARGIN_PX {
        Some(incumbent)
    } else {
        Some(challenger)
    }
}

/// The snap that moves the drawn point. A marker farther than the aperture
/// (the hovered object's nearest point, #1914) is only shown: the rubber band
/// stays on the cursor until the cursor comes near it, and a click still takes
/// it (#2882). Grid snap always moves the point. `cursor` and the marker must
/// share one pixel frame.
pub fn pulling_snap(
    snap: Option<SnapResult>,
    cursor: Point,
    radius_px: f32,
) -> Option<SnapResult> {
    snap.filter(|hit| {
        hit.snap_type == SnapType::Grid || dist2(hit.screen, cursor) <= radius_px * radius_px
    })
}

/// A fixed point that only the settled pass finds: the live pass never
/// evaluates these kinds, and the point does not follow the cursor (a deferred
/// pick's does, so it is left out).
fn settled_only(hit: &SnapResult) -> bool {
    hit.deferred.is_none()
        && matches!(
            hit.snap_type,
            SnapType::ApparentIntersection | SnapType::Perpendicular | SnapType::Tangent
        )
}

/// A discrete point offered from beyond the aperture by the object under the
/// cursor (#1914): only the settled pass makes that offer.
fn hover_offer(hit: &SnapResult, cursor: Point, radius_px: f32) -> bool {
    matches!(
        hit.snap_type,
        SnapType::Endpoint
            | SnapType::Midpoint
            | SnapType::Center
            | SnapType::GeometricCenter
            | SnapType::Node
            | SnapType::Quadrant
            | SnapType::Insertion
            | SnapType::Vertex
            | SnapType::EdgeMidpoint
            | SnapType::FaceCenter
            | SnapType::Knot
    ) && dist2(hit.screen, cursor) >= radius_px * radius_px
}

/// The live pass's snap, keeping a settled pass's marker the live pass cannot
/// produce: an Apparent Intersection, PER or TAN while it stays in the
/// aperture, and the hovered object's offer while `still_hovered` says the
/// cursor is still on that object. Dropping them, every moved pixel blanked
/// the marker until the cursor rested again, and it blinked. The two then
/// rank as in a full pick. `previous` and `cursor` share one frame.
pub fn keep_settled_only(
    live: Option<SnapResult>,
    previous: Option<SnapResult>,
    cursor: Point,
    radius_px: f32,
    still_hovered: impl FnOnce(&SnapResult) -> bool,
) -> Option<SnapResult> {
    let kept = previous.filter(|hit| {
        if settled_only(hit) {
            dist2(hit.screen, cursor) <= radius_px * radius_px
        } else {
            hover_offer(hit, cursor, radius_px) && still_hovered(hit)
        }
    });
    merge_snap(live, kept, cursor)
}

/// Whether the cursor is still on the object `hit` came from, judged as the
/// settled pass judges a hovered object (#1914): within `reach_px`, the
/// snapper's [`Snapper::hover_reach_px`].
#[allow(clippy::too_many_arguments)]
pub fn hovers_source<W: WireSource + ?Sized>(
    hit: &SnapResult,
    wires: &W,
    cursor_world: DVec3,
    cursor_screen: Point,
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
    reach_px: f32,
) -> bool {
    let Some(handle) = hit.source.map(|source| source.handle) else {
        return false;
    };
    wires
        .iter()
        .filter(|wire| wire_source(wire).is_some_and(|source| source.handle == handle))
        .any(|wire| {
            (1..wire.points.len()).any(|i| {
                let foot = nearest_on_segment(cursor_world, wp_f64(wire, i - 1), wp_f64(wire, i));
                dist2(world_to_screen(foot, view_rot, eye, bounds), cursor_screen) < reach_px * reach_px
            })
        })
}

/// The live snap with a deferred TAN/PER beside it, ranked as the full pass
/// ranks one: behind every fixed point, before Nearest on the same spot.
pub fn merge_deferred(
    live: Option<SnapResult>,
    deferred: Option<SnapResult>,
    cursor: Point,
) -> Option<SnapResult> {
    let (Some(hit), Some(offer)) = (live, deferred) else {
        return live.or(deferred);
    };
    let rank = (snap_tier(hit.snap_type), dist2(hit.screen, cursor), snap_priority(hit.snap_type));
    let wins = snap_better(
        snap_tier(SnapType::Nearest),
        dist2(offer.screen, cursor),
        snap_priority(SnapType::Parallel),
        rank,
    );
    Some(if wins { offer } else { hit })
}

/// Merge two live feature passes while retaining a snap confirmed by either
/// pass under the same hysteresis rule used by a full pick.
pub fn merge_stable_preview(
    a: Option<SnapResult>,
    b: Option<SnapResult>,
    cursor: Point,
    previous: Option<SnapResult>,
) -> Option<SnapResult> {
    let best = merge_snap(a, b, cursor);
    let retained = previous.and_then(|old| {
        [a, b]
            .into_iter()
            .flatten()
            .find(|hit| same_discrete_snap(old, hit.world, hit.snap_type))
            .map(|hit| (hit, dist2(hit.screen, cursor)))
    });
    keep_stable_snap(best, retained, cursor)
}

/// Merge paper and viewport snaps using the engine's ordering.
/// Both screen positions must use canvas pixels.
pub fn merge_snap(
    a: Option<SnapResult>,
    b: Option<SnapResult>,
    cursor: Point,
) -> Option<SnapResult> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (at, asub) = (snap_tier(a.snap_type), snap_priority(a.snap_type));
            let (bt, bsub) = (snap_tier(b.snap_type), snap_priority(b.snap_type));
            let bd2 = dist2(b.screen, cursor);
            let ad2 = dist2(a.screen, cursor);
            if snap_better(bt, bd2, bsub, (at, ad2, asub)) {
                Some(b)
            } else {
                Some(a)
            }
        }
        (some, None) | (None, some) => some,
    }
}

/// Candidate ordering: tier first, then cursor distance, and only when two
/// candidates are effectively equidistant (coincident features) the classic
/// sub-priority — so an Endpoint still beats an Intersection sitting on the
/// exact same point. Distances are screen-px²; 4.0 ≈ a 2 px coincidence band.
pub fn snap_better(tier: u8, d2: f32, sub: u8, best: (u8, f32, u8)) -> bool {
    let (bt, bd2, bsub) = best;
    if tier != bt {
        return tier < bt;
    }
    // Two endpoints have the same priority. In the coincidence band an
    // exact endpoint must not lose to a neighbour just because the spatial
    // index happened to visit that neighbour first.
    if (d2 - bd2).abs() > 4.0 || (sub == bsub && sub == snap_priority(SnapType::Endpoint)) {
        return d2 < bd2;
    }
    sub < bsub
}

pub fn snap_priority(t: SnapType) -> u8 {
    match t {
        SnapType::Endpoint => 0,
        SnapType::Intersection => 1,
        SnapType::ApparentIntersection => 2,
        SnapType::Midpoint => 3,
        SnapType::Center | SnapType::GeometricCenter => 4,
        SnapType::Node => 5,
        SnapType::Quadrant => 6,
        SnapType::Insertion => 7,
        SnapType::ObjectPick => 8,
        SnapType::Perpendicular => 9,
        SnapType::Tangent => 10,
        SnapType::Parallel => 11,
        SnapType::Extension => 12,
        SnapType::Nearest => 13,
        SnapType::Grid => 14,
        // 3D discretes sort after the 2D ones so a coincident 2D feature wins
        // the tie-break; distance still decides first (`snap_better`). The
        // face-continuous modes slot alongside their 2D analogues.
        SnapType::Vertex => 15,
        SnapType::EdgeMidpoint => 16,
        SnapType::FaceCenter => 17,
        SnapType::Knot => 18,
        SnapType::FacePerpendicular => 19,
        SnapType::NearestFace => 20,
        SnapType::CloudNode => 21,
    }
}
