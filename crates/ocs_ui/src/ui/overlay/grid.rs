//! The viewport grid: its look, the lines of each pane, and the canvas that draws them.

use super::*;

/// Rendering style for the viewport grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridStyle {
    /// Opacity percentage of the minor lines.
    pub opacity: u8,
    /// Opacity percentage of the major lines.
    pub major_opacity: u8,
    /// Opacity percentage of the axis lines.
    pub axis_opacity: u8,
    pub bg_luminance: f32,
    pub color: [f32; 3],
    /// Draw the coloured X/Y axis lines through the grid origin.
    pub axes: bool,
}

impl GridStyle {
    /// The opacity of major lines without one of their own: one and a half
    /// times that of the minor lines, a clear hierarchy without glare.
    pub fn major_opacity_following(opacity: u8) -> u8 {
        (u16::from(opacity) * 3 / 2).min(100) as u8
    }
}

impl Default for GridStyle {
    fn default() -> Self {
        Self {
            opacity: 18,
            major_opacity: 27,
            axis_opacity: 30,
            bg_luminance: 0.15,
            color: [0.80, 0.80, 0.80],
            axes: true,
        }
    }
}

/// Passed to the canvas when the GRID display is active.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridParams {
    /// Rotation-only view-projection (Camera::view_proj_rte). Grid points are
    /// made relative to `eye` in f64 before projecting, so the grid stays
    /// precise / jitter-free at UTM-scale absolute coordinates.
    pub view_rot: Mat4,
    /// Camera eye in absolute world f64 — subtracted from each grid point.
    pub eye: glam::DVec3,
    pub bounds: iced::Rectangle,
    /// World-space X spacing (GRIDUNIT X, after adaptive scaling).
    /// Rotation does not affect this value, so orbiting cannot rescale the grid.
    pub step_x: f32,
    /// World-space Y spacing (GRIDUNIT Y, after adaptive scaling).
    pub step_y: f32,
    /// Draw every Nth line as a brighter major line. < 2 disables majors.
    pub major_every: u32,
    /// How far the minor lines are faded in, 0..=1 (see [`grid_fade`]).
    pub fade: f32,
    /// Grid origin in absolute world f64 and the active UCS axis directions.
    /// The grid always lies on the active UCS XY plane. Plain WCS passes
    /// `(ZERO, X, Y, Z)`.
    pub origin: glam::DVec3,
    pub axes: (Vec3, Vec3, Vec3),
    /// WCS XY drawing limits. When present, grid lines stop at this rectangle
    /// instead of extending across the full viewport.
    pub limits: Option<(glam::DVec2, glam::DVec2)>,
}

/// Pure result of grid projection — segments in canvas-local coordinates plus
/// the axis extent (in world units along the active UCS axes) that the wrapper
/// uses to size the coloured UCS axes overlay. Returned from `grid_segments` so
/// the renderer-free geometry construction can be unit-tested and benchmarked
/// without an iced `Renderer`.
#[doc(hidden)]
pub struct GridGeometry {
    pub segments: Vec<(Point, Point)>,
    /// Brighter every-Nth lines (major grid). Stroked separately in `draw_grid`.
    pub major_segments: Vec<(Point, Point)>,
    pub axis_extent: f32,
}

impl GridGeometry {
    /// Empty geometry — no segments drawn, axes suppressed. Returned by the
    /// early-exit branches of `grid_segments` (zero-sized bounds, no visible
    /// samples, non-finite step) so the caller never needs to special-case
    /// the `None` path.
    #[doc(hidden)]
    pub fn empty() -> Self {
        Self {
            segments: Vec::new(),
            major_segments: Vec::new(),
            axis_extent: 0.0,
        }
    }
}

/// Cache key for one pane's grid overlay. Identical `GridParams` plus the
/// identical pane clip rectangle and `GridStyle` ⇒ byte-identical pane
/// geometry; that is the invariant the key encodes.
///
/// Bounds are part of the key, not the only key: a pane can pan/zoom inside a
/// single clip rect, so a bounds-only reuse (iced's `geometry::Cache`) would
/// serve a stale grid. The full `GridParams` is required for correctness.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct GridKey {
    pub grids: Vec<GridParams>,
    pub bounds: iced::Rectangle,
    pub style: GridStyle,
    /// Identity of the wipeout set that masks the grid (`Arc` address, 0 =
    /// none). The scene hands out a new `Arc` whenever a wipeout changes.
    pub masks: usize,
    /// Where the physical pixels lie: the lines are placed on them.
    pub pixels: PixelGrid,
}

impl GridKey {
    /// Build a key from the pane's `GridParams`, its clip rectangle, and the
    /// grid style.
    #[doc(hidden)]
    pub fn from_grids(grids: &[GridParams], bounds: iced::Rectangle, style: GridStyle) -> Self {
        Self {
            grids: grids.to_vec(),
            bounds,
            style,
            masks: 0,
            pixels: PixelGrid::default(),
        }
    }
}

/// Wipeouts drawn over the grid. A grid drawn behind the drawing would be
/// hidden by a wipeout; here the grid is an overlay above the GPU scene,
/// so its segments are cut where a wipeout covers them instead.
pub type GridMasks = Option<Arc<Vec<crate::scene::model::hatch_model::HatchModel>>>;

fn grid_masks_id(masks: &GridMasks) -> usize {
    masks
        .as_ref()
        .filter(|m| !m.is_empty())
        .map_or(0, |m| Arc::as_ptr(m) as usize)
}

/// Project each wipeout boundary to pane-local screen space: one entry per
/// wipeout, each a list of rings (NaN separators split rings). Vertices are
/// placed on the wipeout's fill plane exactly as the GPU wipeout pass does
/// (`WipeoutGpu`); a wipeout with a vertex that cannot be projected is skipped.
pub(super) fn project_grid_masks(
    masks: &[crate::scene::model::hatch_model::HatchModel],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
) -> Vec<Vec<Vec<Point>>> {
    let mut out = Vec::new();
    'mask: for mask in masks {
        let plane = mask
            .fill_plane
            .unwrap_or(crate::scene::model::hatch_model::FillPlane {
                origin: [mask.world_origin[0], mask.world_origin[1], 0.0],
                x_axis: [1.0, 0.0, 0.0],
                y_axis: [0.0, 1.0, 0.0],
            });
        let (o, ax, ay) = (
            glam::DVec3::from(plane.origin),
            glam::DVec3::from(plane.x_axis),
            glam::DVec3::from(plane.y_axis),
        );
        let boundary = mask
            .fill_plane_boundary
            .as_deref()
            .unwrap_or(mask.boundary.as_ref());
        let mut rings: Vec<Vec<Point>> = Vec::new();
        let mut ring: Vec<Point> = Vec::new();
        for &[x, y] in boundary.iter() {
            // NaN (model) or GPU_BOUNDARY_SEP (uploaded) separate rings.
            let sep = crate::scene::model::hatch_model::GPU_BOUNDARY_SEP;
            if !(x.is_finite() && y.is_finite()) || x.abs() >= sep || y.abs() >= sep {
                if ring.len() >= 3 {
                    rings.push(std::mem::take(&mut ring));
                }
                ring.clear();
                continue;
            }
            let world = o + ax * x as f64 + ay * y as f64;
            match project_point(view_rot, eye, bounds, world) {
                Some(p) => ring.push(p),
                None => continue 'mask,
            }
        }
        if ring.len() >= 3 {
            rings.push(ring);
        }
        // Cull: a wipeout off this pane or under a pixel cannot hide any grid
        // line, so the cutting cost follows what is on screen, not drawing size.
        let (x0, y0, x1, y1) = rings.iter().flatten().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        );
        let on_pane = x1 >= 0.0 && y1 >= 0.0 && x0 <= bounds.width && y0 <= bounds.height;
        if !rings.is_empty() && on_pane && (x1 - x0 >= 1.0 || y1 - y0 >= 1.0) {
            out.push(rings);
        }
    }
    out
}

/// Cut the parts of each screen segment that lie inside any mask (even-odd
/// over the mask's rings) and return the visible pieces.
#[doc(hidden)]
pub fn mask_grid_segments(
    segments: Vec<(Point, Point)>,
    masks: &[Vec<Vec<Point>>],
) -> Vec<(Point, Point)> {
    if masks.is_empty() {
        return segments;
    }
    let boxes: Vec<(f32, f32, f32, f32)> = masks
        .iter()
        .map(|rings| {
            rings.iter().flatten().fold(
                (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
                |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
            )
        })
        .collect();
    let mut out = Vec::with_capacity(segments.len());
    for (p0, p1) in segments {
        let (sx0, sx1) = (p0.x.min(p1.x), p0.x.max(p1.x));
        let (sy0, sy1) = (p0.y.min(p1.y), p0.y.max(p1.y));
        let d = (p1.x - p0.x, p1.y - p0.y);
        let at = |t: f32| Point::new(p0.x + d.0 * t, p0.y + d.1 * t);
        let mut hidden: Vec<(f32, f32)> = Vec::new();
        for (rings, &(bx0, by0, bx1, by1)) in masks.iter().zip(&boxes) {
            if sx1 < bx0 || sx0 > bx1 || sy1 < by0 || sy0 > by1 {
                continue;
            }
            let mut ts = vec![0.0f32, 1.0];
            for ring in rings {
                for (i, &a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    let e = (b.x - a.x, b.y - a.y);
                    let den = d.0 * e.1 - d.1 * e.0;
                    if den.abs() < f32::EPSILON {
                        continue;
                    }
                    let w = (a.x - p0.x, a.y - p0.y);
                    let t = (w.0 * e.1 - w.1 * e.0) / den;
                    let u = (w.0 * d.1 - w.1 * d.0) / den;
                    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                        ts.push(t);
                    }
                }
            }
            ts.sort_by(f32::total_cmp);
            for w in ts.windows(2) {
                if w[1] - w[0] > 1e-6 && point_in_rings(at((w[0] + w[1]) * 0.5), rings) {
                    hidden.push((w[0], w[1]));
                }
            }
        }
        if hidden.is_empty() {
            out.push((p0, p1));
            continue;
        }
        hidden.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut t = 0.0f32;
        for (h0, h1) in hidden {
            if h0 > t + 1e-6 {
                out.push((at(t), at(h0)));
            }
            t = t.max(h1);
        }
        if t < 1.0 - 1e-6 {
            out.push((at(t), p1));
        }
    }
    out
}

/// Even-odd point-in-polygon over all rings of one mask.
fn point_in_rings(p: Point, rings: &[Vec<Point>]) -> bool {
    let mut inside = false;
    for ring in rings {
        let mut j = ring.len() - 1;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[j]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

/// Cache hit decision: `true` iff `cached` is `Some` and structurally equal to
/// `new`. Reference-based to avoid moving the (potentially large) `Vec` of
/// per-pane params; the caller borrows from the pane entry on both sides.
#[doc(hidden)]
pub fn should_reuse(cached: Option<&GridKey>, new: &GridKey) -> bool {
    match cached {
        Some(old) => old == new,
        None => false,
    }
}

/// One pane's cached grid geometry plus the key that produced it.
pub(super) struct PaneCache {
    pub(super) key: GridKey,
    pub(super) cache: canvas::Cache<iced::Renderer>,
}

impl PaneCache {
    pub(super) fn new(key: GridKey) -> Self {
        Self {
            key,
            cache: canvas::Cache::default(),
        }
    }
}

/// `Program::State` for `GridCanvas`: one cache entry per pane so a navigation
/// in one tile only rebuilds that tile's geometry.
///
/// `RefCell<Vec<...>>` because `Program::draw` takes `&self`; the vec is
/// resized to the current pane count on every frame. Pane identity is the vec
/// index — a layout change that moves a pane to another slot changes that
/// slot's key and forces a rebuild rather than replaying stale geometry.
#[doc(hidden)]
#[derive(Default)]
pub struct GridCanvasState {
    pub(super) panes: RefCell<Vec<Option<PaneCache>>>,
}

impl GridCanvasState {
    /// Match the per-pane storage to the current pane count: drop caches for
    /// panes that no longer exist and leave new panes empty (first draw misses).
    pub(super) fn resize_panes(&self, count: usize) {
        self.panes.borrow_mut().resize_with(count, || None);
    }

    /// `true` when this pane's stored key still describes the request.
    #[doc(hidden)]
    pub fn pane_reuses(&self, index: usize, key: &GridKey) -> bool {
        self.panes
            .borrow()
            .get(index)
            .and_then(Option::as_ref)
            .is_some_and(|pane| should_reuse(Some(&pane.key), key))
    }

    /// Bench/test seam: install `key` for pane `index` without a renderer.
    /// Decision-only — the pane's cache stays empty, so this exercises
    /// `pane_reuses` but a later `draw_cached` on such a pane would replay
    /// empty geometry.
    #[doc(hidden)]
    pub fn store_pane_key(&self, index: usize, key: GridKey) {
        self.resize_panes(index + 1);
        self.panes.borrow_mut()[index] = Some(PaneCache::new(key));
    }

    /// Arc-clone the cached pane geometry; the fork short-circuits on a bounds
    /// match and never invokes the closure. `None` when the pane's stored key
    /// does not describe the request.
    fn draw_cached(
        &self,
        index: usize,
        renderer: &iced::Renderer,
        clip: iced::Rectangle,
        key: &GridKey,
    ) -> Option<canvas::Geometry> {
        let panes = self.panes.borrow();
        let pane = panes.get(index)?.as_ref()?;
        should_reuse(Some(&pane.key), key)
            .then(|| pane.cache.draw_with_bounds(renderer, clip, |_frame| {}))
    }

    /// Rebuild one pane: store its new key, clear its cache (so the closure
    /// runs even when the clip rect is unchanged) and draw only that pane.
    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &self,
        index: usize,
        renderer: &iced::Renderer,
        clip: iced::Rectangle,
        params: &GridParams,
        style: GridStyle,
        key: GridKey,
        masks: &GridMasks,
    ) -> canvas::Geometry {
        let mut panes = self.panes.borrow_mut();
        let pane = panes[index].get_or_insert_with(|| PaneCache::new(key.clone()));
        let pixels = key.pixels;
        pane.key = key;
        pane.cache.clear();
        pane.cache.draw_with_bounds(renderer, clip, |frame| {
            draw_grid(
                frame,
                params.view_rot,
                params.eye,
                params.bounds,
                params.step_x,
                params.step_y,
                params.major_every,
                params.fade,
                params.origin,
                params.axes,
                params.limits,
                style,
                masks.as_deref().map_or(&[], |m| &m[..]),
                pixels,
            )
        })
    }
}

/// Compute the adaptive grid step size (world units) from camera zoom.
///
/// Returns the smallest power-of-5 multiple of 1.0 that places grid lines at
/// least `MIN_GRID_PX` pixels apart at the camera pivot. Both orthographic and
/// perspective cameras have the same vertical scale there. Camera rotation is
/// intentionally absent so orbiting cannot rescale the visible grid or snap.
pub fn compute_grid_step(distance: f32, fov_y: f32, bounds: iced::Rectangle) -> f32 {
    compute_grid_steps(1.0, 1.0, distance, fov_y, bounds, true).0
}

/// Adaptive world-space grid spacing for non-uniform GRIDUNIT X/Y.
///
/// BUG FIX: the old `compute_grid_step` hardcoded a 1.0 base, so the
/// Drafting Settings grid spacing had no effect on the display. The base now
/// comes from the user's GRIDUNIT setting. With `adaptive == true`, each axis
/// is scaled up by powers of 5 until neighbouring lines are at least
/// `MIN_GRID_PX` apart; with `adaptive == false` the raw base is returned so
/// the grid resizes exactly as typed.
pub fn compute_grid_steps(
    base_x: f32,
    base_y: f32,
    distance: f32,
    fov_y: f32,
    bounds: iced::Rectangle,
    adaptive: bool,
) -> (f32, f32) {
    let sanitize = |b: f32| {
        if b.is_finite() && b > 0.0 && b <= 1e9 {
            b
        } else {
            1.0
        }
    };
    let bx = sanitize(base_x);
    let by = sanitize(base_y);
    if !adaptive {
        return (bx, by);
    }
    let half_height = distance * (fov_y * 0.5).tan();
    if !half_height.is_finite() || half_height <= 1e-9 || bounds.height <= 0.0 {
        return (bx, by);
    }
    let px_per_unit = bounds.height / (2.0 * half_height);
    if !px_per_unit.is_finite() || px_per_unit <= 0.0 {
        return (bx, by);
    }
    let adapt = |mut s: f32, base: f32| {
        // Grow-only: shrinking below the user's base would silently change the
        // requested GRIDUNIT when zoomed in. Guard the loop so a degenerate
        // px_per_unit can never spin forever. The overflow fallback returns
        // this axis's own base (returning the other axis's base mixed X/Y).
        let mut guard = 0;
        while s * px_per_unit < MIN_GRID_PX && guard < 32 {
            s *= GRID_GROWTH as f32;
            guard += 1;
            if !s.is_finite() || s > 1e9 {
                return base;
            }
        }
        s
    };
    (adapt(bx, bx), adapt(by, by))
}

/// How far the minor lines of an adaptive grid are faded in, 0..=1.
///
/// The adaptive spacing grows fivefold at once when lines come closer than
/// `MIN_GRID_PX`. The minor lines are gone by then and the major ones have the
/// look of the minor lines they turn into, so nothing jumps at the change.
pub fn grid_fade(
    steps: (f32, f32),
    distance: f32,
    fov_y: f32,
    bounds: iced::Rectangle,
    adaptive: bool,
) -> f32 {
    let gap = steps.0.min(steps.1) * bounds.height / (2.0 * distance * (fov_y * 0.5).tan());
    if !adaptive || !gap.is_finite() || gap <= 0.0 {
        return 1.0;
    }
    let t = ((gap - MIN_GRID_PX) / (FULL_GRID_PX - MIN_GRID_PX)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn grid_overlay<'a>(grid: Vec<GridParams>, style: GridStyle) -> Element<'a, Message> {
    grid_overlay_masked(grid, style, None)
}

/// Like [`grid_overlay`], with the grid cut where `masks` (wipeouts) cover it.
pub fn grid_overlay_masked<'a>(
    grid: Vec<GridParams>,
    style: GridStyle,
    masks: GridMasks,
) -> Element<'a, Message> {
    canvas(GridCanvas { grid, style, masks })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

struct GridCanvas {
    grid: Vec<GridParams>,
    pub(super) style: GridStyle,
    pub(super) masks: GridMasks,
}

impl canvas::Program<Message> for GridCanvas {
    type State = GridCanvasState;

    fn draw(
        &self,
        state: &GridCanvasState,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        state.resize_panes(self.grid.len());

        let mut layers = Vec::with_capacity(self.grid.len());
        for (index, g) in self.grid.iter().enumerate() {
            let gb = g.bounds;
            let cx0 = gb.x.max(0.0);
            let cy0 = gb.y.max(0.0);
            let cx1 = (gb.x + gb.width).min(bounds.width);
            let cy1 = (gb.y + gb.height).min(bounds.height);
            if cx1 <= cx0 || cy1 <= cy0 {
                continue;
            }
            let clip = iced::Rectangle {
                x: cx0,
                y: cy0,
                width: cx1 - cx0,
                height: cy1 - cy0,
            };

            // Hit: this pane's params, clip and the style are unchanged, so its
            // cached geometry is still valid. Other panes are unaffected by a
            // change here — that is the per-pane win.
            let mut key = GridKey::from_grids(std::slice::from_ref(g), clip, self.style);
            key.masks = grid_masks_id(&self.masks);
            key.pixels = PixelGrid {
                scale: crate::ui::icons::pixel_scale(),
                origin: bounds.position(),
            };
            let geometry = state
                .draw_cached(index, renderer, clip, &key)
                .unwrap_or_else(|| {
                    state.draw_pane(index, renderer, clip, g, self.style, key, &self.masks)
                });
            layers.push(geometry);
        }
        layers
    }
}

/// Minimum pixel gap between adjacent grid lines before stepping up to next spacing.
pub(super) const MIN_GRID_PX: f32 = 20.0;
/// Pixel gap from which minor lines have their full opacity.
const FULL_GRID_PX: f32 = 45.0;
/// The factor by which the adaptive spacing grows.
const GRID_GROWTH: u32 = 5;
/// Stop an infinite perspective grid before adjacent lines merge at the horizon.
pub(super) const MIN_HORIZON_GRID_PX: f32 = 5.0;

#[allow(clippy::too_many_arguments)]
fn draw_grid(
    frame: &mut canvas::Frame,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    step_x: f32,
    step_y: f32,
    major_every: u32,
    fade: f32,
    grid_origin: glam::DVec3,
    grid_axes: (Vec3, Vec3, Vec3),
    limits: Option<(glam::DVec2, glam::DVec2)>,
    style: GridStyle,
    masks: &[crate::scene::model::hatch_model::HatchModel],
    pixels: PixelGrid,
) {
    // Nominal widths in logical pixels, drawn as whole physical pixels: what a
    // line loses in width on a coarse screen it loses in opacity instead. The
    // web build keeps the full opacity it always had.
    let width = |nominal: f32| (nominal * pixels.scale).round().max(1.0) as i32;
    let cover = |nominal: f32| {
        if cfg!(target_arch = "wasm32") {
            1.0
        } else {
            (nominal * pixels.scale).min(1.0)
        }
    };
    let opacity = |percent: u8| (f32::from(percent) / 100.0).clamp(0.02, 1.0);
    let minor_alpha = opacity(style.opacity) * cover(0.5);
    let major_alpha = opacity(style.major_opacity) * cover(0.75);
    let [r, g, b] = style.color;
    let screen_masks = project_grid_masks(masks, view_rot, eye, bounds);
    let masked = |segments: Vec<(Point, Point)>| {
        if screen_masks.is_empty() {
            segments
        } else {
            mask_grid_segments(segments, &screen_masks)
        }
    };
    let line_layer = |segments, a| LineLayer {
        segments: masked(segments),
        color: Color { r, g, b, a },
        width: width(0.5),
    };
    let segments = |growth: f32| {
        grid_segments(
            view_rot,
            eye,
            bounds,
            step_x * growth,
            step_y * growth,
            major_every,
            grid_origin,
            grid_axes,
            limits,
        )
    };
    let geometry = segments(1.0);
    let mut layers = Vec::with_capacity(6);
    if style.axes && geometry.axis_extent > 0.0 {
        let extent = (geometry.axis_extent + step_x.max(step_y)) * 1.5;
        let axes = axes_segments(view_rot, eye, bounds, extent.max(10.0), grid_origin, grid_axes);
        let y_green = if style.bg_luminance > 0.5 { 0.60 } else { 0.85 };
        let a = opacity(style.axis_opacity);
        for (segments, (r, g, b)) in mask_axes_segments(axes, bounds, &screen_masks)
            .into_iter()
            .zip([(0.90, 0.20, 0.20), (0.20, y_green, 0.20), (0.20, 0.40, 0.90)])
        {
            layers.push(LineLayer {
                segments,
                color: Color { r, g, b, a },
                width: width(1.0),
            });
        }
    }
    // While the minor lines fade, the major lines that turn into minor ones at
    // the next spacing go over to that look; the others stay major.
    if fade < 1.0 && major_every == GRID_GROWTH {
        let next = segments(GRID_GROWTH as f32);
        layers.push(line_layer(next.major_segments, major_alpha));
        layers.push(line_layer(
            next.segments,
            minor_alpha + (major_alpha - minor_alpha) * fade,
        ));
    } else {
        layers.push(line_layer(geometry.major_segments, major_alpha));
    }
    if fade > 0.0 {
        layers.push(line_layer(geometry.segments, minor_alpha * fade));
    }
    crate::ui::grid_lines::draw(frame, &layers, pixels);
}

/// Captured inputs and derived clip-space constants for one grid projection.
///
/// Pure data: every method below is one phase of the former monolithic
/// `grid_segments` body, moved verbatim so each can be tested in isolation.
pub(super) struct GridProjection {
    pub(super) view_rot: Mat4,
    pub(super) eye: glam::DVec3,
    pub(super) bounds: iced::Rectangle,
    grid_origin: glam::DVec3,
    axis1: Vec3,
    axis2: Vec3,
    pub(super) inv: Mat4,
    plane_normal: Vec3,
    plane_rel: Vec3,
    pub(super) step_x: f32,
    pub(super) step_y: f32,
    derivative_x: f32,
    derivative_y: f32,
    pub(super) major_every: u32,
    row_x_norm: f32,
    row_y_norm: f32,
    pub(super) row_w_norm: f32,
    /// Line indices of the grid node nearest the eye; `grid_clip_origin` sits
    /// on that node, so `project_line` values stay small.
    line_shift: [i32; 2],
    grid_clip_origin: glam::Vec4,
    grid_clip_axis1: glam::Vec4,
    grid_clip_axis2: glam::Vec4,
}

impl GridProjection {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        view_rot: Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        step_x: f32,
        step_y: f32,
        major_every: u32,
        grid_origin: glam::DVec3,
        grid_axes: (Vec3, Vec3, Vec3),
    ) -> Self {
        // Row norms of the view-projection: for a step vector `v` (w = 0),
        // |(view_rot · v).row| ≤ |v| · row_norm. Hoisted once per rebuild; used
        // by the cross-family finiteness bound below.
        let view_rows = view_rot.transpose();
        let row_x_norm = view_rows.x_axis.truncate().length();
        let row_y_norm = view_rows.y_axis.truncate().length();
        let row_w_norm = view_rows.w_axis.truncate().length();

        // Grid is intentionally restricted to the active UCS XY plane.
        let (gx, gy, _gz) = grid_axes;
        let axis1 = gx.normalize_or(Vec3::X);
        let axis2 = gy.normalize_or(Vec3::Y);
        let inv = view_rot.inverse();
        let plane_normal = axis1.cross(axis2).normalize_or(Vec3::Z);
        let plane_rel = (grid_origin - eye).as_vec3();

        // A full grid step is needed to measure adjacent-line distance, but it
        // is too large for the line's local tangent near the eye. A small
        // derivative keeps the tangent measurable without crossing the eye.
        let derivative_x = (step_x * 0.01).max(1e-4);
        let derivative_y = (step_y * 0.01).max(1e-4);

        // Project an infinite world-grid line to its exact screen-space line and
        // intersect it with the viewport rectangle. This remains valid across the
        // perspective horizon; projecting a finite world-space bounding rectangle
        // is only correct for the perpendicular/top view.
        // In f64, from the grid node nearest the eye: at UTM-scale coordinates
        // an f32 `i * step` away from the true origin rounds lines off by
        // pixels, so they no longer meet the (f64) grid snap points (#3240).
        let rel = eye - grid_origin;
        let nearest = |axis: Vec3, step: f32| {
            let k = (rel.dot(axis.as_dvec3()) / f64::from(step)).round();
            if k.is_finite() {
                k.clamp(-1e9, 1e9) as i32
            } else {
                0
            }
        };
        let line_shift = [nearest(axis1, step_x), nearest(axis2, step_y)];
        let node = grid_origin
            + axis1.as_dvec3() * (f64::from(line_shift[0]) * f64::from(step_x))
            + axis2.as_dvec3() * (f64::from(line_shift[1]) * f64::from(step_y));
        let grid_clip_origin = view_rot * (node - eye).as_vec3().extend(1.0);
        let grid_clip_axis1 = view_rot * axis1.extend(0.0);
        let grid_clip_axis2 = view_rot * axis2.extend(0.0);

        Self {
            view_rot,
            eye,
            bounds,
            grid_origin,
            axis1,
            axis2,
            inv,
            plane_normal,
            plane_rel,
            step_x,
            step_y,
            derivative_x,
            derivative_y,
            major_every,
            row_x_norm,
            row_y_norm,
            row_w_norm,
            line_shift,
            grid_clip_origin,
            grid_clip_axis1,
            grid_clip_axis2,
        }
    }

    /// World → viewport-local screen via relative-to-eye: subtract the f64 eye
    /// first so grid points near the camera stay precise at UTM-scale coords.
    /// Shared eye-plane guard — see `project_point` (#46).
    pub(super) fn project(&self, world: glam::DVec3) -> Option<Point> {
        project_point(self.view_rot, self.eye, self.bounds, world)
    }

    /// Same world→screen projection as `project` (bit-identical arithmetic),
    /// additionally returning the homogeneous clip position. The clip
    /// coordinates feed the cross-family finiteness bound in `grid_gap`.
    fn project_clip(&self, world: glam::DVec3) -> Option<(Point, glam::Vec4)> {
        let rel = (world - self.eye).as_vec3();
        let clip = self.view_rot * rel.extend(1.0);
        if !clip.is_finite() || clip.w <= 1e-7 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let screen = Point::new(
            (ndc.x + 1.0) * 0.5 * self.bounds.width,
            (1.0 - ndc.y) * 0.5 * self.bounds.height,
        );
        (screen.x.is_finite() && screen.y.is_finite()).then_some((screen, clip))
    }

    /// Intersect a viewport-local screen ray with the real XY plane. Unlike the
    /// old mid-depth approximation, this covers the complete viewport after an
    /// orbit and also tells us when a ray crosses the perspective horizon.
    /// Returns the world hit together with its validated world→screen
    /// projection (and clip position): every consumer of the hit point needs
    /// `project(world)` as well (gap measurement base), and computing it once
    /// here instead of once per consumer removes a whole projection per
    /// evaluated sample.
    pub(super) fn unproject(&self, sx: f32, sy: f32) -> Option<(glam::DVec3, Point, glam::Vec4)> {
        let ndc_x = (sx / self.bounds.width) * 2.0 - 1.0;
        let ndc_y = 1.0 - (sy / self.bounds.height) * 2.0;
        let near = self.inv.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = self.inv.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        let ray = far - near;
        let denom = ray.dot(self.plane_normal);
        if !near.is_finite() || !far.is_finite() || !denom.is_finite() || denom.abs() < 1e-7 {
            return None;
        }
        let t = (self.plane_rel - near).dot(self.plane_normal) / denom;
        // `far` defines only the unprojection line direction. Its parameter
        // sign is not a reliable front/behind test after the WGPU depth
        // conversion and was cutting the near side during zoom/orbit. The
        // homogeneous clip-W check in `project` is the canonical eye-plane
        // test and also keeps the infinite grid independent of near/far depth.
        if !t.is_finite() {
            return None;
        }
        let hit = near + ray * t;
        if !hit.is_finite() {
            return None;
        }
        let world = self.eye + hit.as_dvec3();
        self.project_clip(world).map(|(p, clip)| (world, p, clip))
    }

    /// Use several interior points because the UCS origin may be off-screen or
    /// arbitrarily close to the perspective horizon. `p` is the hit point's
    /// already-computed screen position (see `unproject`).
    pub(super) fn sample_grid_plane(&self) -> Vec<(glam::Vec2, glam::DVec3, Point)> {
        const SAMPLE_FRACTIONS: [f32; 5] = [0.02, 0.25, 0.5, 0.75, 0.98];
        let mut samples = Vec::with_capacity(SAMPLE_FRACTIONS.len().pow(2));
        for fy in SAMPLE_FRACTIONS {
            for fx in SAMPLE_FRACTIONS {
                let screen = glam::Vec2::new(self.bounds.width * fx, self.bounds.height * fy);
                if let Some((world, p, _)) = self.unproject(screen.x, screen.y) {
                    samples.push((screen, world, p));
                }
            }
        }
        samples
    }

    fn projected_deltas(
        &self,
        world: glam::DVec3,
        p: Point,
        axis: Vec3,
        amount: f32,
    ) -> [Option<glam::Vec2>; 2] {
        [amount, -amount].map(|signed_step| {
            self.project(world + (axis * signed_step).as_dvec3())
                .map(|next| glam::Vec2::new(next.x - p.x, next.y - p.y))
        })
    }

    /// Perpendicular screen gap between the two neighbouring lines of ONE
    /// family at a point on the grid. Measuring the perpendicular component,
    /// rather than point-to-point distance, remains correct for a skewed
    /// perspective grid. Family 0 (lines at a fixed axis1 coordinate) measures
    /// with the axis1 step neighbours against the axis2 tangent; family 1 is
    /// the mirror image — every consumer only reads one family, so computing
    /// both doubled the projections per evaluated sample for nothing.
    ///
    /// BUG FIX: the tangent used a single shared step for both families, so
    /// a non-square GRIDUNIT (step_x != step_y) measured the wrong local
    /// direction. Each family now uses its own derivative.
    fn family_gap(&self, p: Point, world: glam::DVec3, family: usize) -> f32 {
        let (neighbour_axis, tangent_axis, step, derivative) = if family == 0 {
            (self.axis1, self.axis2, self.step_x, self.derivative_y)
        } else {
            (self.axis2, self.axis1, self.step_y, self.derivative_x)
        };
        let neighbours = self.projected_deltas(world, p, neighbour_axis, step);
        let tangents = self.projected_deltas(world, p, tangent_axis, derivative);

        // At the near side of a perspective plane a large +step neighbour may
        // cross behind the eye while the -step neighbour remains perfectly
        // visible (or vice versa). Requiring only +X/+Y cut away that entire
        // near side after zoom-out. Use whichever visible neighbour gives the
        // readable separation for each line family.
        let mut gap = 0.0_f32;
        for neighbour in neighbours.into_iter().flatten() {
            for tangent in tangents.into_iter().flatten() {
                let tangent_len = tangent.length();
                if tangent_len > 1e-6 {
                    let area = (neighbour.x * tangent.y - neighbour.y * tangent.x).abs();
                    gap = gap.max(area / tangent_len);
                }
            }
        }
        gap
    }

    /// Both families in one pass (shared projections), used where both are
    /// read — the anchors for the two line families. The old code ran the
    /// full two-family gap math once per family over the same samples.
    pub(super) fn grid_gaps(&self, p: Point, world: glam::DVec3) -> Option<(f32, f32)> {
        let gap1 = self.family_gap(p, world, 0);
        let gap2 = self.family_gap(p, world, 1);
        (gap1.is_finite() && gap2.is_finite()).then_some((gap1, gap2))
    }

    /// Conservative bound proving that the OTHER family's gap must be finite
    /// at this world point, so its projections can be skipped.
    ///
    /// The other family's gap is `max(|cross product| / tangent_len)` over
    /// projections of `world ± step·axis`; it is non-finite only when one of
    /// those cross products overflows f32 (~3.4e38), which needs screen-space
    /// neighbour/tangent deltas of ~1e19 px. Bound every projection of
    /// `world ± v` (|v| = `step`, a unit axis): its clip position is the
    /// point's own clip plus `view_rot · v`, and any projection that survives
    /// the eye-plane guard has |ndc| ≤ |clip_xy| · 1e7 (clip.w > 1e-7) — or
    /// the tighter |clip_xy| / w_min when the step cannot push the neighbour
    /// near the eye plane. Screen deltas are then ≤ 2·bound, the cross product
    /// ≤ 8·bound², and the gap ≤ 8e6·bound² (tangent_len > 1e-6), so
    /// bound² < 4e31 guarantees finiteness. When the bound does not apply
    /// (absurd steps ~1e9 world units, degenerate view matrices), the cross
    /// gap is computed exactly as before — correct, just not faster.
    fn cross_gap_bounded(&self, clip: glam::Vec4, step: f32) -> bool {
        // The tangent derivative is max(0.01·step, 1e-4), never longer than
        // max(step, 1e-4) — bound both the neighbour and the tangent steps.
        // 1.01 headroom for f32 rounding in the neighbour's mat-vec product.
        let step = step.max(1e-4) * 1.01;
        let w_min = clip.w - step * self.row_w_norm;
        let inv_w = if w_min > 1e-7 { 1.0 / w_min } else { 1e7_f32 };
        let ndc_bound_x = (clip.x.abs() + step * self.row_x_norm) * inv_w;
        let ndc_bound_y = (clip.y.abs() + step * self.row_y_norm) * inv_w;
        let bound_x = (ndc_bound_x + 1.0) * 0.5 * self.bounds.width;
        let bound_y = (ndc_bound_y + 1.0) * 0.5 * self.bounds.height;
        let bound = bound_x.max(bound_y);
        bound.is_finite() && bound * bound < 4.0e31
    }

    /// One family, for the visibility predicates (`trim_line`, `collect_extent`).
    ///
    /// EXACT-semantics note: the old two-family helper returned `None` when
    /// EITHER family's gap was non-finite, but every caller immediately
    /// compared only its own family against `MIN_HORIZON_GRID_PX`. A non-finite
    /// gap is `>= MIN_HORIZON_GRID_PX` too, so the own-family gate is kept
    /// verbatim, and the cross-family finiteness gate is only evaluated when
    /// it is observable — i.e. when this family's gap actually passes the
    /// threshold (otherwise both the old `None` and the new `Some(gap)` read
    /// as "not visible"). Where the gate is observable, it is answered with
    /// the provable `cross_gap_bounded` bound (no-op cost) or, failing that,
    /// by computing the cross gap with the same math as before — the
    /// visibility predicate stays bit-identical to the old code.
    pub(super) fn grid_gap(
        &self,
        p: Point,
        clip: glam::Vec4,
        world: glam::DVec3,
        family: usize,
    ) -> Option<f32> {
        let gap = self.family_gap(p, world, family);
        if !gap.is_finite() {
            return None;
        }
        if gap >= MIN_HORIZON_GRID_PX {
            let cross_step = if family == 0 {
                self.step_y
            } else {
                self.step_x
            };
            if !self.cross_gap_bounded(clip, cross_step)
                && !self.family_gap(p, world, 1 - family).is_finite()
            {
                return None;
            }
        }
        Some(gap)
    }

    /// Trace a family-specific visible region around the viewport perimeter.
    /// When a boundary ray points through the horizon, binary-search back toward
    /// a readable anchor and stop where neighbouring lines reach the minimum gap.
    fn collect_extent(
        &self,
        family: usize,
        anchor_screen: glam::Vec2,
        anchor_world: glam::DVec3,
    ) -> Vec<glam::DVec3> {
        let visible_at = |screen: glam::Vec2| -> Option<glam::DVec3> {
            let (world, p, clip) = self.unproject(screen.x, screen.y)?;
            let gap = self.grid_gap(p, clip, world, family)?;
            (gap >= MIN_HORIZON_GRID_PX).then_some(world)
        };

        const EDGE_STEPS: usize = 12;
        const SEARCH_STEPS: usize = 16;
        let mut hits = vec![anchor_world];
        for i in 0..=EDGE_STEPS {
            let f = i as f32 / EDGE_STEPS as f32;
            let targets = [
                glam::Vec2::new(self.bounds.width * f, 0.0),
                glam::Vec2::new(self.bounds.width * f, self.bounds.height),
                glam::Vec2::new(0.0, self.bounds.height * f),
                glam::Vec2::new(self.bounds.width, self.bounds.height * f),
            ];
            for target in targets {
                if let Some(world) = visible_at(target) {
                    hits.push(world);
                    continue;
                }
                let mut near_screen = anchor_screen;
                let mut far_screen = target;
                let mut near_world = anchor_world;
                for _ in 0..SEARCH_STEPS {
                    let middle = (near_screen + far_screen) * 0.5;
                    if let Some(world) = visible_at(middle) {
                        near_screen = middle;
                        near_world = world;
                    } else {
                        far_screen = middle;
                    }
                }
                hits.push(near_world);
            }
        }
        hits
    }

    fn best_anchors(
        &self,
        samples: &[(glam::Vec2, glam::DVec3, Point)],
    ) -> [Option<(glam::Vec2, glam::DVec3, f32)>; 2] {
        let mut best: [Option<(glam::Vec2, glam::DVec3, f32)>; 2] = [None, None];
        for (screen, world, p) in samples {
            let Some((gap1, gap2)) = self.grid_gaps(*p, *world) else {
                continue;
            };
            for (slot, gap) in best.iter_mut().zip([gap1, gap2]) {
                if slot.is_none_or(|(_, _, best_gap)| gap > best_gap) {
                    *slot = Some((*screen, *world, gap));
                }
            }
        }
        best
    }

    pub(super) fn axis_range(&self, hits: &[glam::DVec3], axis: Vec3) -> Option<(f32, f32)> {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for world in hits {
            let value = (*world - self.grid_origin).as_vec3().dot(axis);
            if value.is_finite() {
                min = min.min(value);
                max = max.max(value);
            }
        }
        (min <= max).then_some((min, max))
    }

    pub(super) fn line_range(&self, min: f32, max: f32, anchor: f32, step: f32) -> (i32, i32) {
        let mut start = (min / step).floor() as i32;
        let mut end = (max / step).ceil() as i32;
        // The pixel-gap cut-off naturally bounds this by viewport resolution. Keep
        // malformed projection data from creating an unbounded CPU loop.
        let limit = ((self.bounds.width + self.bounds.height).ceil() as i32 + 64).max(128);
        let center = (anchor / step).round() as i32;
        start = start.max(center.saturating_sub(limit));
        end = end.min(center.saturating_add(limit));
        (start, end)
    }

    pub(super) fn project_line(&self, family: usize, value: f32) -> Option<(glam::Vec2, glam::Vec2)> {
        let (base, direction) = if family == 0 {
            (
                self.grid_clip_origin + self.grid_clip_axis1 * value,
                self.grid_clip_axis2,
            )
        } else {
            (
                self.grid_clip_origin + self.grid_clip_axis2 * value,
                self.grid_clip_axis1,
            )
        };
        // In f64: the two homogeneous points of a line are nearly parallel
        // (`direction` is one world unit, a fraction of a pixel when zoomed
        // out), so an f32 cross product cancels and moves each line by
        // several pixels, leaving the grid unevenly spaced (#3929).
        let (width, height) = (f64::from(self.bounds.width), f64::from(self.bounds.height));
        let screen_h = |clip: glam::DVec4| {
            glam::DVec3::new(
                (clip.x + clip.w) * 0.5 * width,
                (-clip.y + clip.w) * 0.5 * height,
                clip.w,
            )
        };
        let base = base.as_dvec4();
        let line = screen_h(base).cross(screen_h(base + direction.as_dvec4()));
        if !line.is_finite() || line.x.abs() + line.y.abs() < 1e-12 {
            return None;
        }

        const EDGE_EPS: f32 = 0.5;
        // Stack buffer instead of `Vec::with_capacity(4)`: `project_line` runs
        // once per grid line, and this path used to allocate a heap buffer per
        // line just to hold at most four viewport-edge intersections.
        let mut points = [glam::Vec2::ZERO; 4];
        let mut point_count = 0usize;
        let mut add_point = |point: glam::Vec2| {
            if !point.is_finite()
                || point.x < -EDGE_EPS
                || point.x > self.bounds.width + EDGE_EPS
                || point.y < -EDGE_EPS
                || point.y > self.bounds.height + EDGE_EPS
            {
                return;
            }
            let point = glam::Vec2::new(
                point.x.clamp(0.0, self.bounds.width),
                point.y.clamp(0.0, self.bounds.height),
            );
            if points[..point_count]
                .iter()
                .all(|p: &glam::Vec2| p.distance_squared(point) > 1e-4)
            {
                points[point_count] = point;
                point_count += 1;
            }
        };
        if line.y.abs() > 1e-12 {
            add_point(glam::Vec2::new(0.0, (-line.z / line.y) as f32));
            add_point(glam::Vec2::new(
                self.bounds.width,
                (-(line.x * width + line.z) / line.y) as f32,
            ));
        }
        if line.x.abs() > 1e-12 {
            add_point(glam::Vec2::new((-line.z / line.x) as f32, 0.0));
            add_point(glam::Vec2::new(
                (-(line.y * height + line.z) / line.x) as f32,
                self.bounds.height,
            ));
        }
        if point_count < 2 {
            return None;
        }

        let mut best = (points[0], points[1]);
        let mut best_distance = best.0.distance_squared(best.1);
        for i in 0..point_count {
            for j in i + 1..point_count {
                let distance = points[i].distance_squared(points[j]);
                if distance > best_distance {
                    best = (points[i], points[j]);
                    best_distance = distance;
                }
            }
        }
        Some(best)
    }

    /// Keep only the parts of one projected line where its neighbouring line is
    /// at least the configured physical-pixel gap away. The visible interval is
    /// found in screen space, so oblique/trapezoidal views no longer inherit
    /// rectangular world bounds from the top view. Segments are pushed into
    /// `out` so a fully hidden line no longer allocates (and drops) an empty
    /// `Vec` per line.
    pub(super) fn trim_line(
        &self,
        family: usize,
        p0: glam::Vec2,
        p1: glam::Vec2,
        out: &mut Vec<(Point, Point)>,
    ) {
        let visible = |t: f32| {
            let screen = p0.lerp(p1, t);
            let Some((world, p, clip)) = self.unproject(screen.x, screen.y) else {
                return false;
            };
            let Some(gap) = self.grid_gap(p, clip, world, family) else {
                return false;
            };
            gap >= MIN_HORIZON_GRID_PX
        };
        if self.row_w_norm == 0.0 {
            // A parallel view spaces the lines evenly over the whole plane, so
            // one point answers for all of them.
            if visible(0.5) {
                out.push((
                    Point::new(p0.x + self.bounds.x, p0.y + self.bounds.y),
                    Point::new(p1.x + self.bounds.x, p1.y + self.bounds.y),
                ));
            }
            return;
        }
        let find_transition = |mut low: f32, mut high: f32, low_visible: bool| {
            for _ in 0..14 {
                let middle = (low + high) * 0.5;
                if visible(middle) == low_visible {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            (low + high) * 0.5
        };

        const LINE_SAMPLES: usize = 16;
        let mut previous_t = 0.0_f32;
        let mut previous_visible = visible(previous_t);
        let mut run_start = previous_visible.then_some(previous_t);
        for i in 1..=LINE_SAMPLES {
            let t = i as f32 / LINE_SAMPLES as f32;
            let is_visible = visible(t);
            if is_visible != previous_visible {
                let boundary = find_transition(previous_t, t, previous_visible);
                if is_visible {
                    run_start = Some(boundary);
                } else if let Some(start) = run_start.take() {
                    let a = p0.lerp(p1, start);
                    let b = p0.lerp(p1, boundary);
                    out.push((
                        Point::new(a.x + self.bounds.x, a.y + self.bounds.y),
                        Point::new(b.x + self.bounds.x, b.y + self.bounds.y),
                    ));
                }
            }
            previous_t = t;
            previous_visible = is_visible;
        }
        if let Some(start) = run_start {
            let a = p0.lerp(p1, start);
            out.push((
                Point::new(a.x + self.bounds.x, a.y + self.bounds.y),
                Point::new(p1.x + self.bounds.x, p1.y + self.bounds.y),
            ));
        }
    }

    pub(super) fn is_major(&self, index: i32) -> bool {
        self.major_every >= 2 && (index.rem_euclid(self.major_every as i32) == 0)
    }

    fn coordinate_range(&self, corners: &[glam::DVec3; 4], axis: Vec3) -> (f32, f32) {
        corners
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), corner| {
                let value = (*corner - self.grid_origin).as_vec3().dot(axis);
                (min.min(value), max.max(value))
            })
    }

    pub(super) fn clip_world_line(
        &self,
        family: usize,
        value: f32,
        limit_min: glam::DVec2,
        limit_max: glam::DVec2,
    ) -> Option<(Point, Point)> {
        let (base, direction) = if family == 0 {
            (
                self.grid_origin + (self.axis1 * value).as_dvec3(),
                self.axis2.as_dvec3(),
            )
        } else {
            (
                self.grid_origin + (self.axis2 * value).as_dvec3(),
                self.axis1.as_dvec3(),
            )
        };
        let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut clip_axis = |origin: f64, delta: f64, low: f64, high: f64| {
            if delta.abs() < 1e-12 {
                return origin >= low && origin <= high;
            }
            let a = (low - origin) / delta;
            let b = (high - origin) / delta;
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            t0 <= t1
        };
        if !clip_axis(base.x, direction.x, limit_min.x, limit_max.x)
            || !clip_axis(base.y, direction.y, limit_min.y, limit_max.y)
            || !t0.is_finite()
            || !t1.is_finite()
        {
            return None;
        }
        let p0 = self.project(base + direction * t0)?;
        let p1 = self.project(base + direction * t1)?;
        let local_bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: self.bounds.width,
            height: self.bounds.height,
        };
        clip_seg(p0, p1, local_bounds).map(|(p0, p1)| {
            (
                Point::new(p0.x + self.bounds.x, p0.y + self.bounds.y),
                Point::new(p1.x + self.bounds.x, p1.y + self.bounds.y),
            )
        })
    }

    /// LIMITS bounds the grid, not the UCS axes. Size the axes from the
    /// visible grid plane so X/Y/Z still span the viewport even when the
    /// finite grid rectangle is small or currently off-screen.
    fn limits_extent(&self, samples: &[(glam::Vec2, glam::DVec3, Point)]) -> f32 {
        samples.iter().fold(0.0_f32, |extent, (_, world, _)| {
            let delta = (*world - self.grid_origin).as_vec3();
            extent
                .max(delta.dot(self.axis1).abs())
                .max(delta.dot(self.axis2).abs())
        })
    }

    /// A finite LIMITS rectangle replaces the usual viewport/horizon extent.
    /// Clip each UCS grid line analytically against the WCS XY rectangle, then
    /// project only that finite segment. This keeps the grid bounded even when
    /// the active UCS is rotated.
    fn segments_within_limits(
        &self,
        samples: &[(glam::Vec2, glam::DVec3, Point)],
        limit_min: glam::DVec2,
        limit_max: glam::DVec2,
    ) -> GridGeometry {
        let corners = [
            glam::DVec3::new(limit_min.x, limit_min.y, self.grid_origin.z),
            glam::DVec3::new(limit_max.x, limit_min.y, self.grid_origin.z),
            glam::DVec3::new(limit_max.x, limit_max.y, self.grid_origin.z),
            glam::DVec3::new(limit_min.x, limit_max.y, self.grid_origin.z),
        ];
        let (min1, max1) = self.coordinate_range(&corners, self.axis1);
        let (min2, max2) = self.coordinate_range(&corners, self.axis2);
        let mut minor = Vec::new();
        let mut major = Vec::new();
        let [anchor1, anchor2] = self.best_anchors(samples);
        if let Some((_, anchor_world, gap)) = anchor1 {
            if gap >= MIN_HORIZON_GRID_PX {
                let anchor = (anchor_world - self.grid_origin).as_vec3().dot(self.axis1);
                let (start, end) = self.line_range(min1, max1, anchor, self.step_x);
                for index in start..=end {
                    if let Some(segment) =
                        self.clip_world_line(0, index as f32 * self.step_x, limit_min, limit_max)
                    {
                        if self.is_major(index) {
                            major.push(segment);
                        } else {
                            minor.push(segment);
                        }
                    }
                }
            }
        }
        if let Some((_, anchor_world, gap)) = anchor2 {
            if gap >= MIN_HORIZON_GRID_PX {
                let anchor = (anchor_world - self.grid_origin).as_vec3().dot(self.axis2);
                let (start, end) = self.line_range(min2, max2, anchor, self.step_y);
                for index in start..=end {
                    if let Some(segment) =
                        self.clip_world_line(1, index as f32 * self.step_y, limit_min, limit_max)
                    {
                        if self.is_major(index) {
                            major.push(segment);
                        } else {
                            minor.push(segment);
                        }
                    }
                }
            }
        }
        let mut axis_extent = 0.0_f32;
        let limits_extent = self.limits_extent(samples);
        if limits_extent > 0.0 {
            axis_extent = limits_extent;
        }
        GridGeometry {
            segments: minor,
            major_segments: major,
            axis_extent,
        }
    }

    fn segments_without_limits(
        &self,
        samples: &[(glam::Vec2, glam::DVec3, Point)],
    ) -> GridGeometry {
        let mut all_segments: Vec<(Point, Point)> = Vec::new();
        let mut all_major: Vec<(Point, Point)> = Vec::new();
        let mut axis_extent = 0.0_f32;
        let [anchor1, anchor2] = self.best_anchors(samples);
        // Lines parallel to axis2 (varying axis1 position).
        if let Some((anchor_screen, anchor_world, gap)) = anchor1 {
            if gap >= MIN_HORIZON_GRID_PX {
                let hits = self.collect_extent(0, anchor_screen, anchor_world);
                if let (Some((min1, max1)), Some((min2, max2))) = (
                    self.axis_range(&hits, self.axis1),
                    self.axis_range(&hits, self.axis2),
                ) {
                    let anchor1 = (anchor_world - self.grid_origin).as_vec3().dot(self.axis1);
                    let (start, end) = self.line_range(min1, max1, anchor1, self.step_x);
                    for i in start..=end {
                        let value = i.saturating_sub(self.line_shift[0]) as f32 * self.step_x;
                        if let Some((p0, p1)) = self.project_line(0, value) {
                            if self.is_major(i) {
                                self.trim_line(0, p0, p1, &mut all_major);
                            } else {
                                self.trim_line(0, p0, p1, &mut all_segments);
                            }
                        }
                    }
                    axis_extent =
                        axis_extent.max(min1.abs().max(max1.abs()).max(min2.abs()).max(max2.abs()));
                }
            }
        }

        // Lines parallel to axis1 (varying axis2 position).
        if let Some((anchor_screen, anchor_world, gap)) = anchor2 {
            if gap >= MIN_HORIZON_GRID_PX {
                let hits = self.collect_extent(1, anchor_screen, anchor_world);
                if let (Some((min1, max1)), Some((min2, max2))) = (
                    self.axis_range(&hits, self.axis1),
                    self.axis_range(&hits, self.axis2),
                ) {
                    let anchor2 = (anchor_world - self.grid_origin).as_vec3().dot(self.axis2);
                    let (start, end) = self.line_range(min2, max2, anchor2, self.step_y);
                    for i in start..=end {
                        let value = i.saturating_sub(self.line_shift[1]) as f32 * self.step_y;
                        if let Some((p0, p1)) = self.project_line(1, value) {
                            if self.is_major(i) {
                                self.trim_line(1, p0, p1, &mut all_major);
                            } else {
                                self.trim_line(1, p0, p1, &mut all_segments);
                            }
                        }
                    }
                    axis_extent =
                        axis_extent.max(min1.abs().max(max1.abs()).max(min2.abs()).max(max2.abs()));
                }
            }
        }

        GridGeometry {
            segments: all_segments,
            major_segments: all_major,
            axis_extent,
        }
    }
}

/// Pure, renderer-free projection of the grid for one pane. Returns canvas-local
/// `(Point, Point)` segments plus the axis extent (in world units along the
/// active UCS axes) used by `draw_grid` to size the coloured UCS axes overlay.
///
/// Extracted from `draw_grid` so the geometry construction can be unit-tested
/// and benchmarked without an iced `Renderer`. Behaviour is identical to the
/// inlined version that preceded it.
/// The phases live on `GridProjection`; this orchestrator only
/// validates the inputs, samples the plane and picks the LIMITS or infinite
/// branch.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn grid_segments(
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    step_x: f32,
    step_y: f32,
    major_every: u32,
    grid_origin: glam::DVec3,
    grid_axes: (Vec3, Vec3, Vec3),
    limits: Option<(glam::DVec2, glam::DVec2)>,
) -> GridGeometry {
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return GridGeometry::empty();
    }

    let projection = GridProjection::new(
        view_rot,
        eye,
        bounds,
        step_x,
        step_y,
        major_every,
        grid_origin,
        grid_axes,
    );
    let samples = projection.sample_grid_plane();
    if samples.is_empty() {
        return GridGeometry::empty();
    }

    // Step follows camera zoom only. The previous visible-sample calculation
    // changed depth while orbiting and made the grid jump 1 → 5 → 25.
    // BUG FIX: a single shared step forced square grids; X and Y are now
    // validated independently so GRIDUNIT X/Y resize each family.
    if !step_x.is_finite() || step_x <= 0.0 || !step_y.is_finite() || step_y <= 0.0 {
        return GridGeometry::empty();
    }

    if let Some((limit_min, limit_max)) = limits {
        projection.segments_within_limits(&samples, limit_min, limit_max)
    } else {
        projection.segments_without_limits(&samples)
    }
}

// ── Coloured UCS axes ──────────────────────────────────────────────────────

/// Cut the wipeout masks out of the axis lines. Axis segments are placed with
/// the pane offset while masks are pane-local: shift, cut, shift back. One
/// entry per input axis (same order), so the X/Y/Z colours stay matched.
pub(super) fn mask_axes_segments(
    axes: Vec<(Point, Point)>,
    bounds: iced::Rectangle,
    masks: &[Vec<Vec<Point>>],
) -> Vec<Vec<(Point, Point)>> {
    let local = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
    let back = |p: Point| Point::new(p.x + bounds.x, p.y + bounds.y);
    axes.into_iter()
        .map(|(a, b)| {
            mask_grid_segments(vec![(local(a), local(b))], masks)
                .into_iter()
                .map(|(a, b)| (back(a), back(b)))
                .collect()
        })
        .collect()
}

/// Pure geometry for the coloured axes: per-axis canvas-space segments in X/Y/Z
/// order after the eye-plane guard and frame clip. An axis with either end
/// behind the eye is absent entirely (#46) — screen-space clipping of a
/// mirror-wrapped segment would be garbage, same policy as grid lines.
/// Extracted so the skip/clip/offset contract is unit-testable without a
/// renderer (iced `Frame` needs one).
pub(super) fn axes_segments(
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    extent: f32,
    origin: glam::DVec3,
    axes: (Vec3, Vec3, Vec3),
) -> Vec<(Point, Point)> {
    // Axes run through the UCS origin along the UCS axis directions. NOTE: the
    // pane origin offset below reproduces draw_axes' historical canvas placement
    // verbatim — whether grid geometry as a whole should be pane-local or
    // canvas-placed is a separate open question (see #60), not this fix.
    let w2s = |world: glam::DVec3| -> Option<Point> {
        project_point(view_rot, eye, bounds, world)
            .map(|p| Point::new(p.x + bounds.x, p.y + bounds.y))
    };
    // clip_seg works frame-local: shift, clip, shift back.
    let local = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
    let back = |p: Point| Point::new(p.x + bounds.x, p.y + bounds.y);
    let (ax, ay, az) = axes;
    [ax, ay, az]
        .into_iter()
        .filter_map(|dir| {
            let (p0, p1) = (
                w2s(origin - (dir * extent).as_dvec3())?,
                w2s(origin + (dir * extent).as_dvec3())?,
            );
            let (c0, c1) = clip_seg(local(p0), local(p1), bounds)?;
            Some((back(c0), back(c1)))
        })
        .collect()
}
