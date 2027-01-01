//! Screen tests of world boxes: off screen, on screen, smaller than a pixel.

/// `true` when the world-XY AABB projects entirely outside the
/// viewport rect (extended by [`OFFSCREEN_MARGIN_FRAC`] to absorb pan inertia
/// and avoid edge pop-in). Phase 2.2 mesh-frustum / Phase 2.3 hatch +
/// wipeout cull. Equivalent to a 2D bounding-box rejection test in
/// NDC; uses the same 4-corner projection that LOD picking already
/// does, so the extra cost is negligible. Geometry with a known depth
/// extent calls [`box_offscreen`] instead.
///
/// IMPORTANT: the AABB must be in the same local space (world_offset
/// subtracted) that `view_proj` expects. `WipeoutGpu.world_aabb` rebuilds
/// the absolute local-space rect from `model.world_origin + boundary
/// extents` for this reason; meshes already store an absolute rect.
pub(super) fn aabb_offscreen(
    aabb: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    let [x0, y0, x1, y1] = aabb;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return false;
    }
    let w = clip_w as f32;
    let h = clip_h as f32;
    // A corner behind the perspective eye mirrors across the screen, so the
    // projected union bounds nothing: never cull in that case (#64). Without a
    // depth extent there is no telling where this geometry really sits, so a
    // box entirely behind the eye is kept too.
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
        crate::scene::view::projection::project_ndc(view_rot, eye, glam::DVec3::new(x, y, 0.0))
    });
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    for c in &corners {
        let Some(c) = c else { return false };
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    let mx = w * OFFSCREEN_MARGIN_FRAC;
    let my = h * OFFSCREEN_MARGIN_FRAC;
    max_px < -mx || min_px > w + mx || max_py < -my || min_py > h + my
}

/// 25% pad on each side — matches `view_world_aabb` (wire path), keeps edge
/// geometry rendered while panning before the next upload reaches the GPU.
pub(super) const OFFSCREEN_MARGIN_FRAC: f32 = 0.25;

/// The view a hatch visibility pass ([`Pipeline::compute_hatch_lod`]) was
/// worked out for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HatchLodView {
    pub view_rot: glam::Mat4,
    pub eye: glam::DVec3,
    pub clip: [u32; 2],
    /// [`hatch_gpu::HatchGpu::resident_generation`] of the opaque and the
    /// translucent fills.
    pub fills: [u64; 2],
}

impl HatchLodView {
    /// Whether the visibility worked out for `self` still holds for `now`.
    ///
    /// In a parallel view a pan moves every fill across the screen by the
    /// same amount and changes no fill's size, so the sub-pixel test gives
    /// the same answers. The offscreen test keeps a margin of
    /// [`OFFSCREEN_MARGIN_FRAC`] of the view on each side, so nothing it
    /// culled can reach the screen before the pan has moved past that margin.
    /// A fill it kept may leave the screen; drawing it costs only the clipped
    /// triangles. Anything else (a zoom, an orbit, a resize, new fills, a
    /// perspective view) works it out again.
    pub(crate) fn still_holds(&self, now: &HatchLodView) -> bool {
        if self.fills != now.fills || self.clip != now.clip || self.view_rot != now.view_rot {
            return false;
        }
        // Only a parallel projection keeps every size through a pan.
        if self.view_rot.row(3) != glam::Vec4::W {
            return false;
        }
        let moved = self.view_rot * (now.eye - self.eye).as_vec3().extend(0.0);
        let [w, h] = self.clip.map(|side| side as f32);
        (moved.x * 0.5 * w).abs() <= w * OFFSCREEN_MARGIN_FRAC
            && (moved.y * 0.5 * h).abs() <= h * OFFSCREEN_MARGIN_FRAC
    }
}

/// [`aabb_offscreen`] for a box that has a real depth extent. A tilted or
/// perspective view maps the far face to a different screen rect than the near
/// one, so the test needs all eight corners: projecting the footprint alone
/// would cull geometry that the camera can still see. `depth_ignored` is the
/// caller's [`parallel_view_ignores_depth`] answer, passed in so it is decided
/// once per view rather than once per box.
pub(super) fn box_offscreen(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    match box_footprint(bounds, depth_ignored, view_rot, eye, clip_w, clip_h) {
        BoxFootprint::Unbounded => false,
        BoxFootprint::Behind => true,
        BoxFootprint::Rect([min_px, min_py, max_px, max_py]) => {
            let (mx, my) = offscreen_margins(clip_w, clip_h);
            max_px < -mx || min_px > clip_w as f32 + mx || max_py < -my || min_py > clip_h as f32 + my
        }
    }
}

/// Whether the whole box lands inside the margin [`box_offscreen`] keeps, so
/// that every box inside it is on screen too: the projection of a box in
/// front of the eye stays inside the projection of any box holding it.
pub(super) fn box_onscreen(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> bool {
    match box_footprint(bounds, depth_ignored, view_rot, eye, clip_w, clip_h) {
        BoxFootprint::Rect([min_px, min_py, max_px, max_py]) => {
            let (mx, my) = offscreen_margins(clip_w, clip_h);
            min_px >= -mx && max_px <= clip_w as f32 + mx && min_py >= -my && max_py <= clip_h as f32 + my
        }
        BoxFootprint::Unbounded | BoxFootprint::Behind => false,
    }
}

fn offscreen_margins(clip_w: u32, clip_h: u32) -> (f32, f32) {
    (clip_w as f32 * OFFSCREEN_MARGIN_FRAC, clip_h as f32 * OFFSCREEN_MARGIN_FRAC)
}

/// Where a world box lands on screen.
enum BoxFootprint {
    /// Not bounded on screen: non-finite bounds, or a box straddling the eye
    /// plane, whose projected corners bound nothing.
    Unbounded,
    /// Every corner is behind the eye.
    Behind,
    /// `[min_px, min_py, max_px, max_py]` in pixels.
    Rect([f32; 4]),
}

fn box_footprint(
    bounds: [f64; 6],
    depth_ignored: bool,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> BoxFootprint {
    let [x0, y0, z0, x1, y1, z1] = bounds;
    if ![x0, y0, z0, x1, y1, z1].into_iter().all(f64::is_finite) {
        return BoxFootprint::Unbounded;
    }
    let (z0, z1) = if z0 <= z1 { (z0, z1) } else { (z1, z0) };
    let w = clip_w as f32;
    let h = clip_h as f32;
    let corners = [
        (x0, y0, z0),
        (x1, y0, z0),
        (x0, y1, z0),
        (x1, y1, z0),
        (x0, y0, z1),
        (x1, y0, z1),
        (x0, y1, z1),
        (x1, y1, z1),
    ];
    // The footprint alone bounds the box when the far face lands on the near
    // one: flat geometry, or a view that depth cannot move on screen.
    let corners = if z0 == z1 || depth_ignored {
        &corners[..4]
    } else {
        &corners[..]
    };
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    let mut behind = 0usize;
    for &(x, y, z) in corners {
        // A corner behind the perspective eye mirrors across the screen, so the
        // projected union bounds nothing: never cull a box that straddles the
        // eye plane (#64). One whose every corner is behind it is out of sight.
        let Some(clip) =
            crate::scene::view::projection::project_clip(view_rot, eye, glam::DVec3::new(x, y, z))
        else {
            return BoxFootprint::Unbounded;
        };
        if crate::scene::view::projection::behind_eye(clip) {
            behind += 1;
            continue;
        }
        let c = clip.truncate() / clip.w;
        if !c.is_finite() {
            return BoxFootprint::Unbounded;
        }
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    if behind == corners.len() {
        return BoxFootprint::Behind;
    }
    if behind > 0 {
        return BoxFootprint::Unbounded;
    }
    BoxFootprint::Rect([min_px, min_py, max_px, max_py])
}

/// Whether a point's Z cannot move it on screen: a parallel projection looking
/// straight down the world Z axis at the drawing plane, i.e. the usual plan view.
///
/// `view_proj_rte` zeroes the bottom row for a parallel projection, and a
/// translated view keeps it zero, so `(0, 0, 0, 1)` proves one. Perspective
/// never qualifies — there depth also changes the scale. The tolerance is
/// relative and sits far above the f32 cosine noise of an exact plan rotation
/// (~4e-8), while keeping a view tilted by up to 1e-6 rad on the fast path.
pub(super) fn parallel_view_ignores_depth(view_rot: glam::Mat4) -> bool {
    if view_rot.row(3) != glam::Vec4::W {
        return false;
    }
    let along = view_rot
        .transform_vector3(glam::Vec3::Z)
        .truncate()
        .length();
    let across = view_rot
        .transform_vector3(glam::Vec3::X)
        .truncate()
        .length()
        .max(
            view_rot
                .transform_vector3(glam::Vec3::Y)
                .truncate()
                .length(),
        )
        .max(f32::MIN_POSITIVE);
    along <= across * 1e-6
}

/// What the hatch pass does with a fill in this view: 0 leaves it out (off
/// the screen), 1 draws its triangles, 2 draws it as a dot of the pixels its
/// box covers (under 2 px on screen, where its triangles may miss every
/// sample of a pixel and the fill would be lost). `cull` is its world-XY box
/// on Z = 0 (NaN off it: never culled); `size` its XY box when it lies
/// level, at any height (NaN otherwise): a parallel view shows it at the
/// same size at any height, a perspective view only measures it on Z = 0.
pub(in crate::scene) fn hatch_fill_state(
    cull: [f64; 4],
    size: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> u32 {
    if aabb_offscreen(cull, view_rot, eye, clip_w, clip_h) {
        return 0;
    }
    let measured = if cull[0].is_finite() || view_rot.row(3) != glam::Vec4::W {
        cull
    } else {
        size
    };
    if aabb_below_pixel(measured, view_rot, eye, clip_w, clip_h, 2.0) {
        2
    } else {
        1
    }
}

/// Return `true` when the world-XY AABB's screen-space size is below the
/// given pixel threshold. Used by LOD passes (hatch skip, etc.) to drop
/// draw calls that wouldn't contribute a visible pixel.
pub(super) fn aabb_below_pixel(
    aabb: [f64; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
    threshold_px: f32,
) -> bool {
    let [x0, y0, x1, y1] = aabb;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return false;
    }
    let w = clip_w as f32;
    let h = clip_h as f32;
    // Mirrored corners from behind the eye would fake a tiny or shifted box:
    // keep the draw call when any corner has no real projection (#64).
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
        crate::scene::view::projection::project_ndc(view_rot, eye, glam::DVec3::new(x, y, 0.0))
    });
    let mut min_px = f32::INFINITY;
    let mut max_px = f32::NEG_INFINITY;
    let mut min_py = f32::INFINITY;
    let mut max_py = f32::NEG_INFINITY;
    for c in &corners {
        let Some(c) = c else { return false };
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        if px < min_px {
            min_px = px;
        }
        if px > max_px {
            max_px = px;
        }
        if py < min_py {
            min_py = py;
        }
        if py > max_py {
            max_py = py;
        }
    }
    (max_px - min_px).max(max_py - min_py) < threshold_px
}
