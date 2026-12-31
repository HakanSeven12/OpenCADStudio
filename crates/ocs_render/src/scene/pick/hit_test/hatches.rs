//! Picking hatches, alone and inside a block.

use super::*;

/// Return the Handle of the fill picked at `cursor`: of the fills hit there,
/// the one drawn on top by `draw_depth`.
///
/// A solid or gradient fill is hit anywhere inside its boundary. A pattern
/// fill is hit on its lines: inside its boundary and within `aperture_px` of
/// a stroke of the pattern. Between the lines of a pattern nothing is drawn
/// to pick, so a click there reaches what lies under it, or starts a
/// selection box.
pub fn click_hit_hatch(
    cursor: Point,
    hatches: &HashMap<Handle, HatchModel>,
    view: PaneView,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Option<Handle> {
    let PaneView { bounds, view_rot, eye } = view;
    front_most(
        hatches
            .iter()
            .filter(|(handle, _)| candidate_handles.is_none_or(|handles| handles.contains(handle)))
            .filter(|(_, hatch)| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
            .map(|(&handle, _)| handle),
        draw_depth,
    )
}

/// Like [`click_hit_hatch`] but returns every fill picked at `cursor`, the
/// one drawn on top first.
pub fn hatch_hits_all(
    cursor: Point,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<Handle> {
    let mut hits: Vec<Handle> = hatches
        .iter()
        .filter(|(_, hatch)| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
        .map(|(&handle, _)| handle)
        .collect();
    hits.sort_by(|&a, &b| draw_order(b, a, draw_depth));
    hits
}

/// Like [`click_hit_insert_hatch`] but returns every block with a fill picked
/// at `cursor`, the one drawn on top first.
pub fn insert_hatch_hits_all(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view: PaneView,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let PaneView { bounds, view_rot, eye } = view;
    let mut hits: Vec<Handle> = insert_hatches
        .iter()
        .filter(|(handle, _)| candidate_handles.is_none_or(|handles| handles.contains(handle)))
        .filter(|(_, hatches)| {
            hatches
                .iter()
                .any(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
        })
        .map(|(&handle, _)| handle)
        .collect();
    hits.sort_by(|&a, &b| draw_order(b, a, draw_depth));
    hits
}

/// Same as `click_hit_hatch` but tests block-internal hatches grouped by
/// their parent Insert handle. A hit model returns its Insert so
/// clicking a sub-hatch of a block selects the Insert, matching
/// AutoCAD's behaviour for block sub-entities.
pub fn click_hit_insert_hatch(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view: PaneView,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Option<Handle> {
    let PaneView { bounds, view_rot, eye } = view;
    let picked = |hatches: &Vec<HatchModel>| {
        hatches
            .iter()
            .any(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
    };
    if let Some(handles) = candidate_handles {
        return front_most(
            handles
                .iter()
                .filter(|handle| insert_hatches.get(handle).is_some_and(picked))
                .copied(),
            draw_depth,
        );
    }
    front_most(
        insert_hatches
            .iter()
            .filter(|(_, hatches)| picked(hatches))
            .map(|(&handle, _)| handle),
        draw_depth,
    )
}

/// The layer the fill of `handle` under the cursor is drawn on.
#[allow(clippy::too_many_arguments)]
pub fn insert_hatch_layer_at(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    handle: Handle,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> Option<std::sync::Arc<str>> {
    insert_hatches
        .get(&handle)?
        .iter()
        // The fill drawn last is on top.
        .rev()
        .find(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))?
        .effective_layer
        .clone()
}

/// Of the fills hit at one point, the one drawn on top: the highest draw
/// depth, and of equals the newest handle. Which fill a map happens to list
/// first does not tell.
fn front_most(
    hits: impl Iterator<Item = Handle>,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<Handle> {
    hits.max_by(|&a, &b| draw_order(a, b, draw_depth))
}

/// The fill drawn later is the greater one.
fn draw_order(a: Handle, b: Handle, draw_depth: &crate::scene::slot_table::DrawDepthMap) -> std::cmp::Ordering {
    let depth = |handle: Handle| draw_depth.get(&handle.value()).copied().unwrap_or([0.0; 2]);
    let (da, db) = (depth(a), depth(b));
    da[0]
        .total_cmp(&db[0])
        .then(da[1].total_cmp(&db[1]))
        .then(a.value().cmp(&b.value()))
}

/// Whether a pick at `cursor` takes this fill: inside its boundary and, for
/// a pattern, within `aperture_px` of one of its strokes.
fn hatch_picked_at(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> bool {
    if !hatch_contains_screen_point(hatch, cursor, view_rot, eye, bounds) {
        return false;
    }
    // A sloped fill shows its pattern foreshortened; it keeps the area test.
    if !hatch.lies_level() {
        return true;
    }
    let Some((point, pixels_per_unit)) = ground_point_under(hatch, cursor, view_rot, eye, bounds)
    else {
        return true;
    };
    hatch
        .pattern_distance(point)
        .is_none_or(|distance| distance * pixels_per_unit <= f64::from(aperture_px))
}

/// The point of the hatch's boundary plane (world XY, as the boundary is
/// projected) under `cursor`, and how many pixels a world unit spans there.
/// The projection is followed from the boundary's own frame, a few steps so
/// a perspective view lands on the cursor too.
fn ground_point_under(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<([f64; 2], f64)> {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for &[x, y] in hatch
        .boundary
        .iter()
        .filter(|v| v[0].is_finite() && v[1].is_finite())
    {
        let point = [
            x as f64 + hatch.world_origin[0],
            y as f64 + hatch.world_origin[1],
        ];
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let span = (max[0] - min[0]).max(max[1] - min[1]);
    if !span.is_finite() || span <= 0.0 {
        return None;
    }
    let screen = |point: [f64; 2]| {
        projection::project_screen(
            view_rot,
            eye,
            bounds,
            glam::DVec3::new(point[0], point[1], 0.0),
        )
        .map(|p| [f64::from(p.x), f64::from(p.y)])
    };
    let mut point = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let mut pixels_per_unit = 0.0;
    for _ in 0..4 {
        let at = screen(point)?;
        let along_x = screen([point[0] + span, point[1]])?;
        let along_y = screen([point[0], point[1] + span])?;
        // Screen pixels per world unit along world X and along world Y.
        let ux = [(along_x[0] - at[0]) / span, (along_x[1] - at[1]) / span];
        let uy = [(along_y[0] - at[0]) / span, (along_y[1] - at[1]) / span];
        let det = ux[0] * uy[1] - uy[0] * ux[1];
        if !det.is_finite() || det.abs() < 1e-18 {
            return None;
        }
        pixels_per_unit = det.abs().sqrt();
        let off = [f64::from(cursor.x) - at[0], f64::from(cursor.y) - at[1]];
        let step = [
            (off[0] * uy[1] - uy[0] * off[1]) / det,
            (ux[0] * off[1] - off[0] * ux[1]) / det,
        ];
        point = [point[0] + step[0], point[1] + step[1]];
        if step[0].hypot(step[1]) * pixels_per_unit < 1e-3 {
            break;
        }
    }
    point
        .iter()
        .all(|v| v.is_finite())
        .then_some((point, pixels_per_unit))
}

fn hatch_contains_screen_point(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    // A cursor outside the pane rectangle can't pick a hatch scissored out of a
    // floating viewport. No-op in model space (bounds is the canvas).
    if cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height {
        return false;
    }
    // boundary verts are stored as small f32 offsets from
    // `world_origin` (f64). Reconstruct offset-rel WCS before
    // projecting to screen.
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    screen.len() >= 3 && point_in_polygon(cursor, &screen)
}

/// The fill's boundary on the screen, from where each point lies in the
/// world, height included: a FRONT or RIGHT hatch has no area seen from
/// above (#4896). A vertex behind the eye splits the boundary at a NaN, like
/// any other vertex without a screen position (#64).
fn hatch_screen_outline(
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Point> {
    let (ox, oy) = (hatch.world_origin[0], hatch.world_origin[1]);
    hatch
        .world_outline()
        .into_iter()
        .map(|[x, y, z]| {
            projection::project_screen(view_rot, eye, bounds, glam::DVec3::new(x + ox, y + oy, z))
                .unwrap_or(Point::new(f32::NAN, f32::NAN))
        })
        .collect()
}

/// Return Handles of hatches selected by a completed rectangular selection box.
fn hatch_box_hit(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    let min_x = corner_a.x.min(corner_b.x);
    let max_x = corner_a.x.max(corner_b.x);
    let min_y = corner_a.y.min(corner_b.y);
    let max_y = corner_a.y.max(corner_b.y);
    if max_x < min_x || max_y < min_y || hatch.boundary.is_empty() {
        return false;
    }
    let inside =
        |point: Point| point.x >= min_x && point.x <= max_x && point.y >= min_y && point.y <= max_y;
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    if !screen
        .iter()
        .any(|point| point.x.is_finite() && point.y.is_finite())
    {
        return false;
    }
    if !crossing {
        return screen
            .iter()
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .copied()
            .all(inside);
    }
    let corners = [
        Point::new(min_x, min_y),
        Point::new(max_x, min_y),
        Point::new(max_x, max_y),
        Point::new(min_x, max_y),
    ];
    screen.iter().copied().any(inside)
        || boundary_edges(&screen).into_iter().any(|(start, end)| {
            (0..4).any(|side| {
                segments_intersect(start, end, corners[side], corners[(side + 1) % 4])
            })
        })
        || (corners
            .iter()
            .copied()
            .any(|corner| point_in_polygon(corner, &screen))
            && hatch_shows_stroke_in(hatch, &corners, view_rot, eye, bounds))
}

/// The edges of a fill's projected boundary. Each NaN-separated ring of three or
/// more vertices is closed back to its first vertex, as `point_in_polygon`
/// reads it; a two-vertex run is an explicit edge and stays as it is.
fn boundary_edges(screen: &[Point]) -> Vec<(Point, Point)> {
    let mut edges = Vec::with_capacity(screen.len() + 1);
    for ring in screen.split(|point| !point.x.is_finite() || !point.y.is_finite()) {
        edges.extend(ring.windows(2).map(|edge| (edge[0], edge[1])));
        if let [first, .., last] = ring {
            if ring.len() >= 3 && first != last {
                edges.push((*last, *first));
            }
        }
    }
    edges
}

/// Whether the fill draws something inside the screen polygon `region`, which
/// lies wholly inside the fill's boundary (no boundary vertex or edge reaches
/// it). A pattern draws only its lines, so a region between two of them holds
/// nothing of the fill, as for a click there. A solid or gradient fill, a
/// sloped one, or a pattern with no line to measure fills the whole region.
fn hatch_shows_stroke_in(
    hatch: &HatchModel,
    region: &[Point],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    if !matches!(hatch.pattern, HatchPattern::Pattern(_)) || !hatch.lies_level() {
        return true;
    }
    let mut world = Vec::with_capacity(region.len());
    for &corner in region {
        let Some((point, _)) = ground_point_under(hatch, corner, view_rot, eye, bounds) else {
            return true;
        };
        world.push(point);
    }
    if world.len() < 3 || hatch.pattern_distance(world[0]).is_none() {
        return true;
    }
    hatch.pattern_strokes_within(&world)
}

pub fn box_hit_hatch(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    hatches: &HashMap<Handle, HatchModel>,
    view: PaneView,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let PaneView { bounds, view_rot, eye } = view;
    hatches
        .iter()
        .filter_map(|(&handle, hatch)| {
            if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                return None;
            }
            hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
                .then_some(handle)
        })
        .collect()
}

pub fn box_hit_insert_hatch(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view: PaneView,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let PaneView { bounds, view_rot, eye } = view;
    let mut out = Vec::new();
    if let Some(handles) = candidate_handles {
        for handle in handles {
            if insert_hatches.get(handle).is_some_and(|hatches| {
                let test = |hatch: &HatchModel| {
                    hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
                };
                if crossing {
                    hatches.iter().any(test)
                } else {
                    !hatches.is_empty() && hatches.iter().all(test)
                }
            }) {
                out.push(*handle);
            }
        }
    } else {
        for (handle, hatches) in insert_hatches {
            let test = |hatch: &HatchModel| {
                hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
            };
            let hit = if crossing {
                hatches.iter().any(test)
            } else {
                !hatches.is_empty() && hatches.iter().all(test)
            };
            if hit {
                out.push(*handle);
            }
        }
    }
    out
}

/// Return Handles of hatches selected by a freehand polygon lasso.
fn hatch_polygon_hit(
    poly: &[Point],
    crossing: bool,
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    if poly.len() < 3 || hatch.boundary.is_empty() {
        return false;
    }
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    if !screen
        .iter()
        .any(|point| point.x.is_finite() && point.y.is_finite())
    {
        return false;
    }
    if crossing {
        screen
            .iter()
            .copied()
            .any(|point| point_in_polygon(point, poly))
            || boundary_edges(&screen)
                .into_iter()
                .any(|(start, end)| segment_crosses_polygon(start, end, poly))
            || (poly
                .iter()
                .copied()
                .any(|point| point_in_polygon(point, &screen))
                && hatch_shows_stroke_in(hatch, poly, view_rot, eye, bounds))
    } else {
        screen
            .iter()
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .all(|point| point_in_polygon(*point, poly))
    }
}

pub fn poly_hit_hatch(
    poly: &[Point],
    crossing: bool,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    hatches
        .iter()
        .filter_map(|(&handle, hatch)| {
            if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                return None;
            }
            hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds).then_some(handle)
        })
        .collect()
}

pub fn poly_hit_insert_hatch(
    poly: &[Point],
    crossing: bool,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let mut out = Vec::new();
    if let Some(handles) = candidate_handles {
        for handle in handles {
            if insert_hatches.get(handle).is_some_and(|hatches| {
                let test = |hatch: &HatchModel| {
                    hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds)
                };
                if crossing {
                    hatches.iter().any(test)
                } else {
                    !hatches.is_empty() && hatches.iter().all(test)
                }
            }) {
                out.push(*handle);
            }
        }
    } else {
        for (handle, hatches) in insert_hatches {
            let test = |hatch: &HatchModel| {
                hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds)
            };
            let hit = if crossing {
                hatches.iter().any(test)
            } else {
                !hatches.is_empty() && hatches.iter().all(test)
            };
            if hit {
                out.push(*handle);
            }
        }
    }
    out
}
