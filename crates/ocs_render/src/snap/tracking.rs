//! Object snap tracking: the points acquired by dwelling, the rays through
//! them, and the parallel and apparent-intersection references.

use super::*;

/// A candidate ray, tagged by the group of its origin so two rays sharing an
/// origin (a parallel pencil that only meets at that origin) are never
/// intersected with each other.
struct Ray {
    origin: DVec3,
    dir: DVec3,
    group: usize,
    kind: TrackingKind,
}

const POLAR_GROUP: usize = usize::MAX;
const ORTHO_GROUP: usize = usize::MAX - 1;

impl Ray {
    /// A ray from the command's last point, not from an acquired one.
    fn auxiliary(&self) -> bool {
        self.group == POLAR_GROUP || self.group == ORTHO_GROUP
    }
}

/// The cursor a tracking ray is looked for at, and what limits the rays.
#[derive(Clone, Copy)]
pub struct OtrackQuery {
    pub cursor_world: DVec3,
    pub view_rot: glam::Mat4,
    pub eye: DVec3,
    pub bounds: iced::Rectangle,
    pub polar_step_deg: Option<f32>,
    pub last_point: Option<DVec3>,
    pub required_crossing_ray: Option<(DVec3, DVec3)>,
    /// Ortho on: the axis from `last_point` is a hard lock. Only crossings of
    /// an acquired ray with that axis lock; single tracking rays are
    /// suppressed so the cursor can't leave the ortho axis. (#218)
    pub ortho: bool,
    /// UCS axes in world space: tracking rays follow the active UCS while
    /// their world geometry stays in f64.
    pub ucs_x: DVec3,
    pub ucs_y: DVec3,
}

/// The view the rays are judged in, and the directions they follow.
struct RayFrame {
    view: SnapView,
    /// Use the same aperture as OSNAP so the catch distance is uniform.
    aperture_px: f32,
    polar_step_deg: Option<f32>,
    last_point: Option<DVec3>,
    ucs_x: DVec3,
    ucs_y: DVec3,
    previous_ray: Option<(DVec3, DVec3)>,
}

impl RayFrame {
    /// Prefer the same acquired reference when two currently valid
    /// tracking rays lie within four screen pixels of each other.
    /// The point is always recomputed on a live ray: no stale guide.
    fn rank(&self, ray: &Ray, distance_px: f32) -> f32 {
        otrack_ray_score(self.previous_ray, ray.origin, ray.dir, distance_px)
    }

    fn screen_dist(&self, w: DVec3) -> f32 {
        let s = self.view.screen(w);
        let cursor_screen = self.view.cursor_screen;
        ((s.x - cursor_screen.x).powi(2) + (s.y - cursor_screen.y).powi(2)).sqrt()
    }

    fn direction(&self, degrees: f64) -> DVec3 {
        let ar = degrees.to_radians();
        self.ucs_x * ar.cos() + self.ucs_y * ar.sin()
    }

    /// Only rays near the cursor direction can fall inside the aperture.
    /// Quantize that direction and keep its two neighbours; enumerating all
    /// 180 rays at a 1° polar increment multiplied every tracking-point and
    /// ray-intersection check for no observable benefit.
    fn ray_angles(&self, origin: DVec3) -> Vec<f64> {
        let Some(step) = self.polar_step_deg.filter(|s| *s > 1e-3) else {
            return vec![0.0, 90.0];
        };
        let d = self.view.cursor_world - origin;
        let ux = d.dot(self.ucs_x);
        let uy = d.dot(self.ucs_y);
        if ux * ux + uy * uy < 1e-24 {
            return vec![0.0];
        }
        let step = step as f64;
        let angle = uy.atan2(ux).to_degrees().rem_euclid(180.0);
        let nearest = (angle / step).round() * step;
        let mut out = vec![
            (nearest - step).rem_euclid(180.0),
            nearest.rem_euclid(180.0),
            (nearest + step).rem_euclid(180.0),
        ];
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        out
    }

    /// The rays from the last point: the polar ones, and under an ortho lock the
    /// ortho axes.
    fn push_auxiliary(&self, ortho_lock: bool, rays: &mut Vec<Ray>) {
        let Self { polar_step_deg, last_point, .. } = *self;
        if let (Some(_), Some(lp)) = (polar_step_deg.filter(|s| *s > 1e-3), last_point) {
            for angle in self.ray_angles(lp) {
                rays.push(Ray {
                    origin: lp,
                    dir: self.direction(angle),
                    group: POLAR_GROUP,
                    kind: TrackingKind::Generic,
                });
            }
        }
        // Ortho axis rays from `last_point`, so a tracking ray crossing the
        // ortho axis locks on-axis (the useful corner-finding case). (#218)
        if let (true, Some(lp)) = (ortho_lock, last_point) {
            for &adeg in &[0.0_f64, 90.0] {
                rays.push(Ray {
                    origin: lp,
                    dir: self.direction(adeg),
                    group: ORTHO_GROUP,
                    kind: TrackingKind::Generic,
                });
            }
        }
    }

    /// The crossing of two vectors from distinct origins nearest the cursor.
    fn crossing(
        &self,
        rays: &[Ray],
        required_crossing_ray: Option<(DVec3, DVec3)>,
        ortho_lock: bool,
    ) -> Option<OtrackHit> {
        let mut best_x: Option<(f32, OtrackHit)> = None;
        for i in 0..rays.len() {
            for j in (i + 1)..rays.len() {
                if rays[i].group == rays[j].group {
                    continue;
                }
                if required_crossing_ray.is_some_and(|(origin, dir)| {
                    !((rays[i].origin == origin && rays[i].dir == dir)
                        || (rays[j].origin == origin && rays[j].dir == dir))
                }) {
                    continue;
                }
                // Under an ortho lock only crossings that involve the ortho axis
                // are valid — every other crossing lies off it. (#218)
                if ortho_lock && rays[i].group != ORTHO_GROUP && rays[j].group != ORTHO_GROUP {
                    continue;
                }
                let Some(x) =
                    line_intersect_xy(rays[i].origin, rays[i].dir, rays[j].origin, rays[j].dir)
                else {
                    continue;
                };
                if required_crossing_ray.is_some_and(|(origin, dir)| {
                    let len2 = dir.x * dir.x + dir.y * dir.y;
                    let t = ((x.x - origin.x) * dir.x + (x.y - origin.y) * dir.y) / len2;
                    t < 0.05
                }) {
                    continue;
                }
                let sd = self.screen_dist(x);
                if sd < self.aperture_px {
                    // Report an acquired tracking ray (not an auxiliary
                    // last_point ray) as base/dir for typed-distance entry.
                    let (ot, other) = if rays[i].auxiliary() {
                        (&rays[j], &rays[i])
                    } else {
                        (&rays[i], &rays[j])
                    };
                    let score = self.rank(ot, sd);
                    if !best_x.as_ref().is_none_or(|(bd, _)| score < *bd) {
                        continue;
                    }
                    // Point each ray the way the crossing lies from its own
                    // origin, so the guide drawn for it runs through the lock
                    // rather than away from it.
                    let outward = |ray: &Ray| {
                        let t = (x.x - ray.origin.x) * ray.dir.x + (x.y - ray.origin.y) * ray.dir.y;
                        if t >= 0.0 {
                            ray.dir
                        } else {
                            -ray.dir
                        }
                    };
                    let dir_out = outward(ot);
                    best_x = Some((
                        score,
                        OtrackHit {
                            aligned: x,
                            dir: dir_out,
                            base: ot.origin,
                            // The vector the reported one crosses. Both are
                            // drawn, so the intersection reads as one. (#1313)
                            cross: Some((other.origin, outward(other))),
                            kind: ot.kind,
                        },
                    ));
                }
            }
        }
        best_x.map(|(_, h)| h)
    }

    /// The point of a single ray nearest the cursor.
    fn alignment(&self, rays: &[Ray]) -> Option<OtrackHit> {
        let cursor_world = self.view.cursor_world;
        let mut best: Option<(f32, OtrackHit)> = None;
        for ray in rays {
            let t = (cursor_world.x - ray.origin.x) * ray.dir.x
                + (cursor_world.y - ray.origin.y) * ray.dir.y;
            let aligned = DVec3::new(
                ray.origin.x + ray.dir.x * t,
                ray.origin.y + ray.dir.y * t,
                ray.origin.z,
            );
            let sd = self.screen_dist(aligned);
            let score = self.rank(ray, sd);
            if sd < self.aperture_px && best.as_ref().is_none_or(|(bd, _)| score < *bd) {
                let dir_out = if t >= 0.0 { ray.dir } else { -ray.dir };
                best = Some((
                    score,
                    OtrackHit {
                        aligned,
                        dir: dir_out,
                        base: ray.origin,
                        // A single-ray alignment has no second vector.
                        cross: None,
                        kind: ray.kind,
                    },
                ));
            }
        }
        best.map(|(_, h)| h)
    }
}


impl Snapper {
    /// The frame loop can finish a stationary acquisition without polling
    /// the geometry on every frame. A return visit can also release a point.
    pub fn tracking_dwell_deadline(&self) -> Option<Instant> {
        if self.dwell_acquired || self.last_snap_world.is_none() || !self.tracking_active() {
            return None;
        }
        Some(self.dwell_since? + Self::TRACKING_DWELL)
    }

    /// Update dwell tracking from the current snap result.
    pub fn update_otrack_dwell<W: WireSource + ?Sized>(
        &mut self,
        snap: Option<SnapResult>,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        // Extension uses acquired points even when OTRACK is off. (#262)
        if !self.tracking_active() {
            self.last_snap_world = None;
            self.dwell_since = None;
            self.dwell_acquired = false;
            self.dwell_observations = 0;
            return;
        }
        // Acquire only stable geometric snap points for OTRACK. (#716)
        let snap_world = snap.and_then(|hit| {
            matches!(
                hit.snap_type,
                SnapType::Endpoint
                    | SnapType::Midpoint
                    | SnapType::Center
                    | SnapType::Node
                    | SnapType::Quadrant
                    | SnapType::Intersection
                    | SnapType::Insertion
                    | SnapType::ApparentIntersection
            )
            .then_some(hit.world)
        });
        // With OTRACK off, acquisition is Extension-driven, and Extension tracks
        // a line only from a real segment endpoint — so acquire endpoints only.
        // This stops a paused cursor on an extension foot (or a midpoint/centre)
        // from being acquired and evicting, through the 4-point cap, the very
        // endpoint the user acquired — the reason the marker vanished after a
        // few pauses (#262). OTRACK keeps acquiring any snap point.
        let endpoints_only = !self.otrack_enabled;
        // The cursor must rest near a snap point for this long before it is
        // acquired, so that brushing past snap points while moving the mouse
        // does not create accidental tracking points.
        const DWELL_MS: u128 = Snapper::TRACKING_DWELL.as_millis();
        const DWELL_PX: f32 = 8.0;
        const MIN_OBSERVATIONS: u8 = 1;

        match snap_world {
            None => {
                // Leaving all geometry: capture the point we were dwelling on if
                // it qualified, before the reset loses it.
                self.acquire_on_leave(now, DWELL_MS, MIN_OBSERVATIONS, wires, endpoints_only);
                self.last_snap_world = None;
                self.dwell_since = None;
                self.dwell_acquired = false;
                self.dwell_observations = 0;
            }
            Some(p) => {
                // Convert to screen to measure pixel distance.
                let is_same = if let Some(prev) = self.last_snap_world {
                    let dp = world_to_screen(p, view_rot, eye, bounds);
                    let dp2 = world_to_screen(prev, view_rot, eye, bounds);
                    let dx = dp.x - dp2.x;
                    let dy = dp.y - dp2.y;
                    (dx * dx + dy * dy).sqrt() < DWELL_PX
                } else {
                    false
                };
                if is_same {
                    self.dwell_observations = self.dwell_observations.saturating_add(1);
                    let elapsed = self
                        .dwell_since
                        .map_or(0, |t| now.duration_since(t).as_millis());
                    if !self.dwell_acquired
                        && self.dwell_observations >= MIN_OBSERVATIONS
                        && elapsed >= DWELL_MS
                    {
                        self.dwell_acquired = true;
                        // Coming back to an acquired point and pausing on it
                        // releases it; otherwise the pause acquires it. Staying
                        // on the point (jitter inside the aperture) does
                        // neither, as `dwell_acquired` latches until the cursor
                        // leaves.
                        let existing = self
                            .tracking_points
                            .iter()
                            .position(|t| (*t - p).length() <= tracking_point_tolerance(p));
                        match existing {
                            Some(index) => self.release_tracking_point(index),
                            None => self.acquire_tracking_point(p, wires, endpoints_only),
                        }
                    }
                } else {
                    // Moved to a different snap point: capture the previous one
                    // first if it was dwelt on long enough, so a pause-then-drag
                    // gesture reliably acquires it even without in-place events.
                    self.acquire_on_leave(now, DWELL_MS, MIN_OBSERVATIONS, wires, endpoints_only);
                    self.last_snap_world = Some(p);
                    self.dwell_since = Some(now);
                    self.dwell_acquired = false;
                    self.dwell_observations = 1;
                }
            }
        }
    }
    /// A pointer move the snap pass did not sample: when the cursor is
    /// farther than the snap aperture from the point it was dwelling on, that
    /// dwell ends as a sampled move off the point would end it, so coming back
    /// and pausing again acquires or releases afresh. Smaller moves keep it.
    pub fn note_unsampled_move<W: WireSource + ?Sized>(
        &mut self,
        cursor: iced::Point,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        let Some(point) = self.last_snap_world else {
            return;
        };
        let screen = world_to_screen(point, view_rot, eye, bounds);
        let (dx, dy) = (screen.x - cursor.x, screen.y - cursor.y);
        if dx * dx + dy * dy <= self.osnap_radius_px.powi(2) {
            return;
        }
        self.update_otrack_dwell(None, wires, view_rot, eye, bounds, now);
    }

    /// Return whether this acquisition point has already been captured.
    /// Used when the fast cursor preview needs to preserve dwell state without
    /// repeatedly scanning geometric directions for an already acquired point.
    pub fn has_tracking_point(&self, point: DVec3) -> bool {
        self.tracking_points
            .iter()
            .any(|p| (*p - point).length() <= tracking_point_tolerance(point))
    }

    /// Immediately acquire the explicitly engaged grip as a tracking point.
    ///
    /// A grip was deliberately selected by the user, so unlike ordinary cursor
    /// acquisition it should not require dwell before OTRACK/Extension can use
    /// its original position and incident edge directions.
    ///
    /// `wires` must be the frozen pre-drag geometry. It is used only here to
    /// capture directions; it is never added to normal OSNAP candidates.
    pub fn acquire_grip_tracking_point<W: WireSource + ?Sized>(&mut self, p: DVec3, wires: &W) {
        if !self.tracking_active() {
            return;
        }

        // With OTRACK disabled, Extension remains endpoint-only.
        let endpoints_only = !self.otrack_enabled;

        self.acquire_tracking_point(p, wires, endpoints_only);
    }
    /// Drop the tracking point at `index` with its edge directions.
    fn release_tracking_point(&mut self, index: usize) {
        self.tracking_points.remove(index);
        if index < self.tracking_dirs.len() {
            self.tracking_dirs.remove(index);
        }
        if index < self.tracking_perp_dirs.len() {
            self.tracking_perp_dirs.remove(index);
        }
        if index < self.tracking_temp.len() {
            self.tracking_temp.remove(index);
        }
    }

    /// Remove only dwell-acquired points, keeping explicitly acquired TT
    /// points across a point commit.
    pub fn clear_acquired_tracking_points(&mut self) {
        // Walk backwards so removing an earlier index cannot shift the flags
        // of the points still to be examined.
        let mut i = self.tracking_points.len();
        while i > 0 {
            i -= 1;
            if !self.tracking_temp.get(i).copied().unwrap_or(false) {
                self.release_tracking_point(i);
            }
        }
    }

    /// Acquire a temporary tracking point from the typed TT modifier. This
    /// bypasses dwell and the endpoint-only filter: the user asked for this
    /// exact point. It follows the same 7-point cap and reports the evicted
    /// point so the overlay can mark it.
    pub fn acquire_temporary_tracking_point(&mut self, p: DVec3) {
        if !p.is_finite() {
            return;
        }
        if self
            .tracking_points
            .iter()
            .any(|t| (*t - p).length() <= tracking_point_tolerance(p))
        {
            return;
        }
        self.evict_oldest_tracking_point();
        self.tracking_points.push(p);
        self.tracking_dirs.push(Vec::new());
        self.tracking_perp_dirs.push(Vec::new());
        self.tracking_temp.push(true);
    }

    fn evict_oldest_tracking_point(&mut self) {
        if self.tracking_points.len() < MAX_TRACKING_POINTS {
            return;
        }
        self.tracking_evicted = self.tracking_points.first().copied();
        self.release_tracking_point(0);
    }

    /// Add `p` as a tracking point (capturing its corner edge directions) unless
    /// it is already tracked; drops the oldest when the 7-point cap is reached.
    /// Edge directions are scanned once here, at acquisition, so OTRACK can align
    /// to a segment's extension without rescanning geometry per move (#219).
    pub(super) fn acquire_tracking_point<W: WireSource + ?Sized>(
        &mut self,
        p: DVec3,
        wires: &W,
        endpoints_only: bool,
    ) {
        if self
            .tracking_points
            .iter()
            .any(|t| (*t - p).length() <= tracking_point_tolerance(p))
        {
            return;
        }
        // Edge directions double as an endpoint test: a point with no incident
        // segment — a midpoint, centre, intersection or extension foot — has
        // none. Extension-driven acquisition (#262) keeps only endpoints.
        let (dirs, perp_dirs) = tracking_dirs_at(p, wires);
        if endpoints_only && dirs.is_empty() {
            return;
        }
        self.evict_oldest_tracking_point();
        self.tracking_points.push(p);
        self.tracking_dirs.push(dirs);
        self.tracking_perp_dirs.push(perp_dirs);
        self.tracking_temp.push(false);
    }

    /// If the cursor dwelt on a snap point long enough but the in-place check
    /// never fired (a perfectly still cursor emits no move events, so the timer
    /// is only re-examined once the cursor moves off), acquire it now as the
    /// cursor leaves. This makes "pause on a corner, then drag along its edge"
    /// reliably capture the corner (#219).
    fn acquire_on_leave<W: WireSource + ?Sized>(
        &mut self,
        now: Instant,
        dwell_ms: u128,
        min_observations: u8,
        wires: &W,
        endpoints_only: bool,
    ) {
        if self.dwell_acquired || self.dwell_observations < min_observations {
            return; // already handled by the in-place branch
        }
        let Some(prev) = self.last_snap_world else {
            return;
        };
        let elapsed = self
            .dwell_since
            .map_or(0, |t| now.duration_since(t).as_millis());
        if elapsed >= dwell_ms {
            self.acquire_tracking_point(prev, wires, endpoints_only);
        }
    }

    /// Project the cursor onto acquired tracking rays and eligible crossings.
    /// `previous_ray` is the ray the last projection followed.
    pub fn otrack_snap(
        &self,
        query: OtrackQuery,
        previous_ray: Option<(DVec3, DVec3)>,
    ) -> Option<OtrackHit> {
        let OtrackQuery {
            cursor_world,
            view_rot,
            eye,
            bounds,
            polar_step_deg,
            last_point,
            required_crossing_ray,
            ortho,
            ucs_x,
            ucs_y,
        } = query;
        // A point created by typed distance along Extension/OTRACK carries
        // that source direction for exactly one following point. Perpendicular
        // OSNAP may use it even when F11 tracking itself is off.
        let carried_perp = if self.is_on(SnapType::Perpendicular) {
            self.post_distance_perp_dir.zip(last_point)
        } else {
            None
        };

        let has_temporary = self.tracking_temp.iter().any(|t| *t);
        if ((!self.otrack_enabled && !has_temporary) || self.tracking_points.is_empty())
            && carried_perp.is_none()
        {
            return None;
        }

        let view = SnapView {
            cursor_world,
            cursor_screen: world_to_screen(cursor_world, view_rot, eye, bounds),
            view_rot,
            eye,
            bounds,
        };
        let frame = RayFrame {
            view,
            aperture_px: self.osnap_radius_px,
            polar_step_deg,
            last_point,
            ucs_x,
            ucs_y,
            previous_ray,
        };
        let mut rays = self.tracking_rays(&frame, carried_perp);
        // OTRACK rays come first; the auxiliary rays appended below (polar from
        // last_point, ortho axis from last_point) only participate in
        // intersection locking, never in single-ray fallback.
        let otrack_ray_count = rays.len();
        let ortho_lock = ortho && last_point.is_some();
        frame.push_auxiliary(ortho_lock, &mut rays);

        let crossing = frame.crossing(&rays, required_crossing_ray, ortho_lock);
        if crossing.is_some() || required_crossing_ray.is_some() {
            return crossing;
        }

        // With Ortho on and a base point, the axis is a hard lock: no single
        // tracking ray may pull the cursor off it. Only crossings with the
        // ortho axis (handled above) lock; otherwise defer to the caller's
        // ortho constraint. (#218)
        if ortho_lock {
            return None;
        }

        frame.alignment(&rays[..otrack_ray_count])
    }

    /// The rays through the acquired points, and the one carried to a point
    /// placed by typed distance.
    fn tracking_rays(&self, frame: &RayFrame, carried_perp: Option<(DVec3, DVec3)>) -> Vec<Ray> {
        let mut rays: Vec<Ray> = Vec::new();
        for (gi, &tp) in self.tracking_points.iter().enumerate() {
            for adeg in frame.ray_angles(tp) {
                rays.push(Ray {
                    origin: tp,
                    dir: frame.direction(adeg),
                    group: gi,
                    kind: TrackingKind::Generic,
                });
            }
            // Tracking along the corner's own supporting lines (both
            // outward extension and the segment interior). Directions are
            // stored in world space and are orientation-independent here.
            if let Some(edirs) = self.tracking_dirs.get(gi) {
                for &d in edirs {
                    rays.push(Ray {
                        origin: tp,
                        dir: d,
                        group: gi,
                        kind: TrackingKind::Extension,
                    });
                }
            }
            // Perpendicular tracking ray through the acquired point.
            //
            // This is intentionally OTRACK-only. `tracking_dirs` continues to contain
            // only real edge directions so Extension and extended intersections are not
            // polluted by synthetic perpendicular rays. (#695)
            if self.is_on(SnapType::Perpendicular) {
                if let Some(pdirs) = self.tracking_perp_dirs.get(gi) {
                    for &d in pdirs {
                        rays.push(Ray {
                            origin: tp,
                            dir: d,
                            group: gi,
                            kind: TrackingKind::Perpendicular,
                        });
                    }
                }
            }
            // Ray from the command's base point toward this acquired corner:
            // once the first point is placed, the cursor can lock onto the line
            // joining that base point and an existing corner — the direction
            // *between* them, not only the ortho/polar axes or the corner's own
            // edges. Grouped with the corner so it never self-intersects with
            // that corner's other rays (they meet only at the corner).
            if let Some(bp) = frame.last_point {
                let d = tp - bp;
                let len2 = d.x * d.x + d.y * d.y;
                if len2 > 1e-24 {
                    let inv = 1.0 / len2.sqrt();
                    rays.push(Ray {
                        origin: bp,
                        dir: DVec3::new(d.x * inv, d.y * inv, 0.0),
                        group: gi,
                        kind: TrackingKind::Generic,
                    });
                }
            }
        }
        // Typed distance along an Extension/OTRACK ray creates a new point
        // that still knows the direction it came from. Offer exactly one
        // perpendicular ray through that new point for the following pick.
        if let Some((dir, origin)) = carried_perp {
            rays.push(Ray {
                origin,
                dir,
                group: self.tracking_points.len(),
                kind: TrackingKind::Perpendicular,
            });
        }
        rays
    }

    /// Carry the direction of a reference ray used by typed-distance entry
    /// into the next point, as its perpendicular construction direction.
    pub fn remember_distance_reference(&mut self, dir: DVec3) {
        let planar = DVec3::new(dir.x, dir.y, 0.0);
        self.post_distance_perp_dir = planar
            .try_normalize()
            .map(|unit| DVec3::new(-unit.y, unit.x, 0.0));
    }

    /// Clear all acquired tracking points (e.g. when command ends).
    pub fn clear_tracking(&mut self) {
        self.tracking_points.clear();
        self.tracking_dirs.clear();
        self.tracking_perp_dirs.clear();
        self.tracking_temp.clear();
        self.tracking_evicted = None;
        self.post_distance_perp_dir = None;
        self.parallel_ref = None;
        self.parallel_dwell = None;
        self.apparent_ref = None;
        self.last_snap_world = None;
        self.dwell_since = None;
        self.dwell_acquired = false;
        self.dwell_observations = 0;
        self.centre_cue = None;
    }

    /// Parallel snap acquisition. When the Parallel object snap is on, hovering
    /// a line (or polyline segment) for a short dwell acquires it as the parallel
    /// reference (its direction + a point on it, which marks it on screen); the
    /// reference persists once the cursor moves off so the user can then draw
    /// parallel to it. Dwelling on the SAME reference line again removes it
    /// (toggle). Curves (circle/arc/ellipse) are ignored — "parallel to a curve"
    /// is undefined. Call on every viewport move. (#277)
    pub fn update_parallel<W: WireSource + ?Sized>(
        &mut self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        if !(self.snap_enabled && self.is_on(SnapType::Parallel)) {
            self.parallel_ref = None;
            self.parallel_dwell = None;
            return;
        }
        const PAR_DWELL_MS: u128 = 150;
        let parallel = |a: DVec3, b: DVec3| (a.x * b.x + a.y * b.y).abs() > 0.9998;
        let Some((dir, pt)) = nearest_segment(
            cursor_world,
            wires,
            view_rot,
            eye,
            bounds,
            self.osnap_radius_px,
        ) else {
            // Off all lines: drop the in-progress candidate, keep the reference.
            self.parallel_dwell = None;
            return;
        };
        // Restart the dwell when the hovered line changes (different direction,
        // or a parallel line far from the candidate's point on screen).
        let same_candidate = self.parallel_dwell.is_some_and(|(cd, cp, _, _)| {
            parallel(cd, dir)
                && screen_perp_dist(pt, cp, cd, view_rot, eye, bounds) < self.osnap_radius_px
        });
        match self.parallel_dwell {
            Some((cd, cp, since, fired)) if same_candidate => {
                if !fired && now.duration_since(since).as_millis() >= PAR_DWELL_MS {
                    // Dwelt long enough: acquire this line, or remove it if it is
                    // already the reference (hovering it a second time toggles).
                    let is_ref = self.parallel_ref.is_some_and(|(rd, rp)| {
                        parallel(rd, dir)
                            && screen_perp_dist(pt, rp, rd, view_rot, eye, bounds)
                                < self.osnap_radius_px
                    });
                    self.parallel_ref = if is_ref { None } else { Some((dir, pt)) };
                    self.parallel_dwell = Some((cd, cp, since, true));
                }
            }
            _ => self.parallel_dwell = Some((dir, pt, now, false)),
        }
    }

    /// Extended Apparent Intersection acquisition: with Apparent
    /// Intersection on, the first line the cursor passes over becomes
    /// [`Self::apparent_ref`]. Call on every viewport move. (#5311)
    pub fn update_apparent_ref<W: WireSource + ?Sized>(
        &mut self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) {
        if !(self.snap_enabled && self.is_on(SnapType::ApparentIntersection)) {
            self.apparent_ref = None;
            return;
        }
        if self.apparent_ref.is_none() {
            self.apparent_ref = nearest_segment(
                cursor_world,
                wires,
                view_rot,
                eye,
                bounds,
                self.osnap_radius_px,
            );
        }
    }

    /// Extended Apparent Intersection: with the cursor on a line other than
    /// [`Self::apparent_ref`], the point where the two lines would cross on
    /// screen if both were extended, taken on the hovered line. (#5311)
    pub fn extended_apparent_snap<W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<SnapResult> {
        if !(self.snap_enabled && self.is_on(SnapType::ApparentIntersection)) {
            return None;
        }
        let (ref_dir, ref_pt) = self.apparent_ref?;
        let (dir, pt) = nearest_segment(
            cursor_world,
            wires,
            view_rot,
            eye,
            bounds,
            self.osnap_radius_px,
        )?;
        // Both lines as the view shows them, in f64 so the snapped point is
        // exact: the view's screen axes are the first two rows of its matrix
        // (a perspective view's divide is left out, as it bends no line).
        let m = view_rot.as_dmat4();
        let (rx, ry) = (m.row(0).truncate(), m.row(1).truncate());
        let flat = |v: DVec3| glam::DVec2::new(rx.dot(v), ry.dot(v));
        let (a0, ad) = (flat(ref_pt), flat(ref_dir));
        let (b0, bd) = (flat(pt), flat(dir));
        let denom = bd.perp_dot(ad);
        // Parallel on screen, the same line under the cursor again, or a
        // line seen end-on.
        if denom.abs().partial_cmp(&(1e-6 * ad.length() * bd.length())) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        let world = pt + dir * ((a0 - b0).perp_dot(ad) / denom);
        let screen = world_to_screen(world, view_rot, eye, bounds);
        if !self.snap_in_bounds(screen, bounds) {
            return None;
        }
        Some(SnapResult {
            world,
            screen,
            snap_type: SnapType::ApparentIntersection,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        })
    }

    /// Parallel lock: if the cursor's direction from `base` runs parallel to the
    /// acquired reference, snap the point onto the line through `base` parallel
    /// to the reference (locking when the cursor sits within the snap aperture
    /// of that line). Independent of OTRACK. (#277)
    pub fn parallel_snap(
        &self,
        cursor_world: DVec3,
        base: Option<DVec3>,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<SnapResult> {
        if !(self.snap_enabled && self.is_on(SnapType::Parallel)) {
            return None;
        }
        let (dir, _) = self.parallel_ref?;
        let base = base?;
        let d = cursor_world - base;
        // Need a bit of travel from the base, and the cursor must be pulling
        // roughly along the reference (not backward-only noise near the base).
        if (d.x * d.x + d.y * d.y).sqrt() < self.grid_spacing as f64 * 0.01 {
            return None;
        }
        let t = d.x * dir.x + d.y * dir.y;
        let locked = base + dir * t;
        let sl = world_to_screen(locked, view_rot, eye, bounds);
        let sc = world_to_screen(cursor_world, view_rot, eye, bounds);
        if dist2(sl, sc) > self.osnap_radius_px * self.osnap_radius_px {
            return None; // cursor not near the parallel line — don't lock
        }
        Some(SnapResult {
            world: locked,
            screen: sl,
            snap_type: SnapType::Parallel,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        })
    }
}

/// World-coordinate precision for identifying the same physical point.
/// Never use the view's grid spacing: at a coarse zoom it can treat two
/// distinct vertices several metres apart as a single OTRACK reference.
fn tracking_point_tolerance(p: DVec3) -> f64 {
    1e-8_f64.max(2e-12 * p.x.abs().max(p.y.abs()))
}

/// Rank only tracking rays which were calculated from acquired points in
/// this exact frame. A small bias toward the same origin/axis prevents guide
/// lines from swapping at nearly identical cursor distances.
pub(super) fn otrack_ray_score(
    previous: Option<(DVec3, DVec3)>,
    base: DVec3,
    dir: DVec3,
    distance_px: f32,
) -> f32 {
    let retained = previous.is_some_and(|(old_base, old_dir)| {
        (old_base - base).length_squared() < 1e-12 && old_dir.dot(dir).abs() > 0.9999
    });
    distance_px - if retained { 4.0 } else { 0.0 }
}

/// Tracking directions through `p`, in one pass: the alignment ray along each
/// segment that ENDS at `p`, and the perpendicular of each segment that PASSES
/// THROUGH it.
///
/// The two ask different questions of the same segments, and the scan is the
/// expensive part — asking separately would walk the whole drawing twice for
/// every acquisition. Both are deduped by near-parallelism and capped.
///
/// Edge rays let the cursor track a segment's extension rather than only the
/// ortho/polar axes (#219); their sign is kept, because Extension needs to know
/// which way the segment left the corner, so two opposite collinear edges stay
/// distinct. Perpendicular rays are OTRACK's alone and describe an infinite
/// line, so one direction covers both sides (#695).
///
/// Scanned once, at acquisition — not per move. The edge list is empty when `p`
/// is not a segment endpoint (midpoint / centre / node), which is what makes it
/// double as the endpoint test.
pub(super) fn tracking_dirs_at<W: WireSource + ?Sized>(p: DVec3, wires: &W) -> (Vec<DVec3>, Vec<DVec3>) {
    // Acquired points and reconstructed wire vertices are both f64. Keep a
    // small scale-aware window for double-single reconstruction residuals
    // without allowing unrelated UTM-scale vertices to match.
    let tol = 1e-8_f64.max(2e-12 * p.x.abs().max(p.y.abs()));
    let tol2 = tol * tol;
    let mut edges: Vec<DVec3> = Vec::new();
    let mut perps: Vec<DVec3> = Vec::new();
    let mut consider = |a: DVec3, b: DVec3| {
        if !a.x.is_finite() || !b.x.is_finite() {
            return false;
        }
        let seg_len = {
            let seg = b - a;
            (seg.x * seg.x + seg.y * seg.y).sqrt()
        };
        if seg_len < 1e-9 {
            return false;
        }
        let at_a = (a - p).length_squared() < tol2;
        let at_b = (b - p).length_squared() < tol2;

        if at_a || at_b {
            // Store the outward ray from the acquired endpoint.
            let seg = if at_a { a - b } else { b - a };
            let d = DVec3::new(seg.x / seg_len, seg.y / seg_len, 0.0);
            if !edges.iter().any(|e| e.x * d.x + e.y * d.y > 0.99996) {
                edges.push(d);
            }
        }

        // A perpendicular needs only that `p` lie on the segment — the whole
        // point of #695 is tracking away from a point partway along a line, not
        // just from its ends.
        if at_a || at_b || (nearest_on_segment(p, a, b) - p).length_squared() <= tol2 {
            let seg = b - a;
            let perp = DVec3::new(-seg.y / seg_len, seg.x / seg_len, 0.0);
            // Opposite perpendiculars describe the same infinite tracking line.
            let known = |list: &[DVec3]| {
                list.iter()
                    .any(|d| (d.x * perp.x + d.y * perp.y).abs() > 0.99996)
            };
            // Also skip a perpendicular that lands on a direction the edge rays
            // already cover: at a square corner one segment's perpendicular is
            // the other's own ray, and two rays down the same line are two
            // things for the cursor to choose between that look identical.
            if !known(&perps) && !known(&edges) {
                perps.push(perp);
            }
        }

        edges.len() >= 6 && perps.len() >= 6
    };
    // A chain (polyline) keeps its straight segments even when an arc
    // segment gives it quadrants.
    let is_round = |wire: &WireModel| {
        wire.key_vertices.is_empty()
            && wire
                .snap_pts
                .iter()
                .any(|(_, hint)| matches!(hint, SnapHint::Quadrant | SnapHint::Center))
    };
    if let Some(segments) = indexed_segments(wires) {
        for segment in segments {
            if wires.source_wire(segment.wire).is_some_and(is_round) {
                continue;
            }
            if consider(segment.a, segment.b) {
                break;
            }
        }
        return (edges, perps);
    }
    'outer: for wire in wires.iter() {
        if is_round(wire) {
            continue;
        }
        let n = wire.points.len();
        if n < 2 {
            continue;
        }
        for i in 0..n - 1 {
            let a = wp_f64(wire, i);
            let b = wp_f64(wire, i + 1);
            if consider(a, b) {
                break 'outer;
            }
        }
    }
    (edges, perps)
}
