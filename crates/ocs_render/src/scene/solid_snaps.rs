//! The snap points and faces solids offer.

use super::*;
use crate::scene::model::mesh_model::{BrepSnaps, MeshModel};
use crate::snap::{
    closest_point_on_tri_2d, foot_on_triangle, snap_better, snap_priority, snap_tier, SnapType,
};

/// A point of a mesh set's own space in model space.
fn set_to_world(set: &MeshLodSet, p: glam::DVec3) -> glam::DVec3 {
    match &set.instance_transform {
        Some(xform) => {
            let v = xform.apply(document::types::Vector3::new(p.x, p.y, p.z));
            glam::DVec3::new(v.x, v.y, v.z)
        }
        None => p,
    }
}

/// A box of a mesh set's own space as one of model space.
fn set_world_box(set: &MeshLodSet, lo: [f64; 3], hi: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    if set.instance_transform.is_none() {
        return (lo, hi);
    }
    let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for corner in 0..8 {
        let pick = |k: usize| if corner >> k & 1 == 0 { lo[k] } else { hi[k] };
        let p = set_to_world(set, glam::DVec3::new(pick(0), pick(1), pick(2)));
        for (k, value) in p.to_array().into_iter().enumerate() {
            out.0[k] = out.0[k].min(value);
            out.1[k] = out.1[k].max(value);
        }
    }
    out
}

/// The corners of a triangle of `lod` in model space, `None` when one is
/// missing or not finite.
fn triangle_corners(set: &MeshLodSet, lod: &MeshModel, tri: &[u32]) -> Option<[glam::DVec3; 3]> {
    let mut v = [glam::DVec3::ZERO; 3];
    for (slot, index) in v.iter_mut().zip(tri.iter()) {
        let (Some(high), low) = (
            lod.verts.get(*index as usize),
            lod.verts_low
                .get(*index as usize)
                .copied()
                .unwrap_or([0.0; 3]),
        ) else {
            return None;
        };
        *slot = set_to_world(set, glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        ));
        if !slot.is_finite() {
            return None;
        }
    }
    Some(v)
}

/// One search for the snap of solid meshes nearest the cursor.
struct SolidSnapQuery<'a> {
    cursor: [f32; 2],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    aperture_px: f32,
    base: Option<glam::DVec3>,
    modes: crate::snap::SolidMeshSnapModes,
    clip: Option<&'a crate::snap::ViewportSnapClip>,
    /// (tier, d2, sub, eye-depth², handle, hit): engine ordering, then
    /// nearer-to-eye (coincident faces share pixels — the top face must
    /// beat the bottom one), then the handle as a final deterministic
    /// tie-break (mesh iteration order is not stable).
    best: Option<(u8, f32, u8, f64, u64, crate::snap::SnapResult)>,
}

impl SolidSnapQuery<'_> {
    /// Eye-plane guard: a triangle behind the perspective eye mirrors onto
    /// visible pixels and would otherwise win a snap for a hidden face (#64).
    fn project(&self, world: glam::DVec3) -> Option<[f32; 2]> {
        let ndc = crate::scene::view::projection::project_ndc(self.view_rot, self.eye, world)?;
        Some([
            (ndc.x + 1.0) * 0.5 * self.bounds.width,
            (1.0 - ndc.y) * 0.5 * self.bounds.height,
        ])
    }

    fn in_bounds(&self, s: [f32; 2]) -> bool {
        s[0] >= 0.0 && s[0] <= self.bounds.width && s[1] >= 0.0 && s[1] <= self.bounds.height
    }

    /// Keeps a snap found at `screen` when it is inside the aperture and
    /// better than the best so far.
    fn consider(
        &mut self,
        snap_type: SnapType,
        world: glam::DVec3,
        screen: [f32; 2],
        d2: f32,
        handle: Handle,
    ) {
        let near = d2 < self.aperture_px * self.aperture_px;
        if !near
            || !self.in_bounds(screen)
            || self.clip.is_some_and(|clip| {
                !clip.contains_screen_point(iced::Point::new(screen[0], screen[1]), self.bounds)
            })
        {
            return;
        }
        let (tier, sub) = (snap_tier(snap_type), snap_priority(snap_type));
        let depth2 = (world - self.eye).length_squared();
        let better = match &self.best {
            None => true,
            Some((bt, bd2, bs, bdepth2, bh, _)) => {
                snap_better(tier, d2, sub, (*bt, *bd2, *bs))
                    || (tier == *bt
                        && (d2 - *bd2).abs() <= 1e-4
                        && sub == *bs
                        && (depth2 < *bdepth2 || (depth2 == *bdepth2 && handle.value() < *bh)))
            }
        };
        if better {
            self.best = Some((
                tier,
                d2,
                sub,
                depth2,
                handle.value(),
                crate::snap::SnapResult {
                    world,
                    screen: iced::Point::new(screen[0], screen[1]),
                    snap_type,
                    tangent_obj: None,
                    deferred: None,
                    extension_base: None,
                    extension_base2: None,
                    extension_origin: None,
                    extension_dir: None,
                    viewport: None,
                    source: Some(crate::snap::DimensionAssociationSource::inferred(handle)),
                    secondary_source: None,
                    model_point: None,
                },
            ));
        }
    }

    /// Looks at the drawn edges of `set`: nearest points, feet of
    /// perpendiculars and the centres of circular edges.
    fn edges(&mut self, set: &MeshLodSet, snaps: &BrepSnaps, handle: Handle) {
        let (edges, lows) = set.geometry_edges();
        let point = |i: usize| {
            let high = edges[i];
            let low = lows.get(i).copied().unwrap_or([0.0; 3]);
            set_to_world(set, glam::DVec3::new(
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ))
        };
        // Centre, unit normal and radius in model space.
        let circles: Vec<(glam::DVec3, glam::DVec3, f64)> = if self.modes.edge_centre {
            snaps
                .circles
                .iter()
                .filter_map(|(c, n, r)| {
                    let (c, n) = (glam::DVec3::from_array(*c), glam::DVec3::from_array(*n));
                    let centre = set_to_world(set, c);
                    let normal = (set_to_world(set, c + n) - centre).normalize_or_zero();
                    let rim = set_to_world(set, c + n.any_orthonormal_vector() * *r);
                    (normal != glam::DVec3::ZERO).then(|| (centre, normal, rim.distance(centre)))
                })
                .collect()
        } else {
            Vec::new()
        };
        // Only the drawn edges: the isolines that follow them are no edges.
        for i in 0..snaps.edge_verts.min(edges.len()) / 2 {
            let (a, b) = (point(2 * i), point(2 * i + 1));
            if !(a.is_finite() && b.is_finite()) {
                continue;
            }
            let (Some(sa), Some(sb)) = (self.project(a), self.project(b)) else {
                continue;
            };
            if self.cursor[0] < sa[0].min(sb[0]) - self.aperture_px
                || self.cursor[0] > sa[0].max(sb[0]) + self.aperture_px
                || self.cursor[1] < sa[1].min(sb[1]) - self.aperture_px
                || self.cursor[1] > sa[1].max(sb[1]) + self.aperture_px
            {
                continue;
            }
            let (dx, dy) = (sb[0] - sa[0], sb[1] - sa[1]);
            let length2 = dx * dx + dy * dy;
            let t = if length2 > 0.0 {
                (((self.cursor[0] - sa[0]) * dx + (self.cursor[1] - sa[1]) * dy) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = [sa[0] + dx * t, sa[1] + dy * t];
            let d2 = (q[0] - self.cursor[0]).powi(2) + (q[1] - self.cursor[1]).powi(2);
            if self.modes.edge_nearest {
                self.consider(SnapType::Nearest, a.lerp(b, t as f64), q, d2, handle);
            }
            if d2 < self.aperture_px * self.aperture_px {
                for (centre, normal, radius) in &circles {
                    let tolerance = 1e-3 * radius;
                    let on = |p: glam::DVec3| {
                        (p.distance(*centre) - radius).abs() <= tolerance
                            && (p - *centre).dot(*normal).abs() <= tolerance
                    };
                    if on(a) && on(b) {
                        if let Some(screen) = self.project(*centre) {
                            self.consider(SnapType::Center, *centre, screen, d2, handle);
                        }
                    }
                }
            }
            if let Some(base3d) = self.base.filter(|_| self.modes.edge_perpendicular) {
                let ab = b - a;
                let along = (base3d - a).dot(ab) / ab.length_squared();
                if (0.0..=1.0).contains(&along) {
                    let foot = a + ab * along;
                    if let Some(sf) = self.project(foot) {
                        let d2 = (sf[0] - self.cursor[0]).powi(2) + (sf[1] - self.cursor[1]).powi(2);
                        self.consider(SnapType::Perpendicular, foot, sf, d2, handle);
                    }
                }
            }
        }
    }

    /// Looks at one face triangle of `set`.
    fn face_triangle(&mut self, set: &MeshLodSet, lod: &MeshModel, tri: &[u32], handle: Handle) {
        let Some(corners) = triangle_corners(set, lod, tri) else {
            return;
        };
        let [a, b, c] = corners;
        let (Some(sa), Some(sb), Some(sc)) = (self.project(a), self.project(b), self.project(c)) else {
            return;
        };
        // Per-triangle screen reject before any 3D work.
        let (tx0, ty0) = (sa[0].min(sb[0]).min(sc[0]), sa[1].min(sb[1]).min(sc[1]));
        let (tx1, ty1) = (sa[0].max(sb[0]).max(sc[0]), sa[1].max(sb[1]).max(sc[1]));
        if self.cursor[0] < tx0 - self.aperture_px
            || self.cursor[0] > tx1 + self.aperture_px
            || self.cursor[1] < ty0 - self.aperture_px
            || self.cursor[1] > ty1 + self.aperture_px
        {
            return;
        }
        if self.modes.face_nearest {
            let (q, d2, w) = closest_point_on_tri_2d(self.cursor, sa, sb, sc);
            if d2 < self.aperture_px * self.aperture_px {
                let world = a * w[0] as f64 + b * w[1] as f64 + c * w[2] as f64;
                self.consider(SnapType::NearestFace, world, q, d2, handle);
            }
        }
        if let Some(base3d) = self.base.filter(|_| self.modes.face_perpendicular) {
            if let Some(foot) = foot_on_triangle(base3d, a, b, c) {
                if let Some(sf) = self.project(foot) {
                    let dx = sf[0] - self.cursor[0];
                    let dy = sf[1] - self.cursor[1];
                    self.consider(
                        SnapType::FacePerpendicular,
                        foot,
                        sf,
                        dx * dx + dy * dy,
                        handle,
                    );
                }
            }
        }
    }
}

impl Scene {
    /// True for the modeler solid families whose wire path is an empty shell
    /// (their geometry lives in the mesh pipeline): B-rep corners for those
    /// come from the mesh edge list instead of wire points.
    pub(super) fn is_solid_shell_entity(entity: &EntityType) -> bool {
        matches!(
            entity,
            EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
        )
    }

    /// B-rep snap points for a solid ([`crate::scene::model::solid_model::brep_snaps`]): its
    /// vertices, edge middles, circular edges' centres and quadrants and planar face centres.
    /// Read from what its mesh kept, else from its cached kernel body, else from its ACIS data.
    /// A mesh from no B-rep offers the corners where its drawn edges meet or end; the joints of
    /// a curve's chords are no corners. Empty for non-solids.
    pub fn solid_snap_points(
        &self,
        handle: Handle,
    ) -> Vec<(glam::DVec3, crate::scene::model::wire_model::SnapHint)> {
        use crate::scene::convert::solid3d_tess::{region_record, solid_record};
        use crate::scene::model::solid_model::brep_snaps_of;
        use crate::scene::model::wire_model::SnapHint;
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Vec::new();
        };
        if !Self::is_solid_shell_entity(entity) {
            return Vec::new();
        }
        let set = self
            .models.meshes
            .get(&handle)
            .or_else(|| self.models.block_meshes.get(&handle));
        let points = |snaps: &crate::scene::model::mesh_model::BrepSnaps| {
            snaps.points.iter().map(|(p, hint)| (glam::DVec3::from_array(*p), *hint)).collect()
        };
        if let Some(snaps) = set.and_then(|set| set.brep_snaps.as_deref()) {
            return points(snaps);
        }
        if let Some(body) = self.models.solid_models.get(&handle) {
            return points(&brep_snaps_of(body));
        }
        if let Some(set) = set {
            let (edges, lows) = set.geometry_edges();
            let mut degree: HashMap<[u64; 3], (glam::DVec3, usize)> = HashMap::default();
            for (a, b) in crate::scene::model::mesh_model::solid_edge_segments(edges, lows) {
                for p in [a, b] {
                    degree.entry([p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]).or_insert((p, 0)).1 += 1;
                }
            }
            return degree
                .into_values()
                .filter(|(_, count)| *count != 2)
                .map(|(p, _)| (p, SnapHint::Vertex))
                .collect();
        }
        match entity {
            EntityType::Solid3D(s) => solid_record(s),
            EntityType::Region(r) => region_record(r),
            _ => None,
        }
        .map(|body| points(&brep_snaps_of(&body)))
        .unwrap_or_default()
    }

    /// Attach solid B-rep snaps to the entity's shell wire (the empty wire
    /// carrying only the insertion snap). History/construction wires keep
    /// their own points and are left alone; non-solids are untouched.
    /// Idempotent: a wire already carrying 3D snaps is skipped, so shared
    /// memo entries can pass through every assembly path safely.
    ///
    /// A solid the open left to the background job gets them when its mesh
    /// comes in and it is drawn again: read here, its body would be lifted
    /// and meshed now, one after another, for the points alone.
    pub fn attach_solid_snaps(&self, handle: Handle, wires: &mut [WireModel]) {
        use crate::scene::model::wire_model::SnapHint;
        if self.models.pending_meshes.contains(&handle) {
            return;
        }
        let points = self.solid_snap_points(handle);
        if points.is_empty() {
            return;
        }
        for wire in wires.iter_mut() {
            if !wire.points.is_empty() {
                continue;
            }
            if wire.snap_pts.iter().any(|(_, hint)| {
                matches!(
                    hint,
                    SnapHint::Vertex
                        | SnapHint::EdgeMidpoint
                        | SnapHint::FaceCenter
                        | SnapHint::Knot
                )
            }) {
                continue;
            }
            wire.snap_pts.extend(points.iter().copied());
        }
    }

    /// Live snaps on solid meshes for a command point: Nearest-to-face (screen
    /// nearest point on a mesh triangle) and Perpendicular-to-face (foot from
    /// `base` onto a triangle), and on the edges a B-rep solid
    /// draws the 2D Nearest and Perpendicular, and the Centre of a circular
    /// edge with the cursor on its rim. Solids placed by block references
    /// answer where the reference puts them (the Model view's placements).
    ///
    /// Mesh triangles carry no B-rep face grouping, so faces are individual
    /// triangles here: the pre-baked `FaceCenter` hints (true B-rep faces) are
    /// the separate discrete counterpart.
    pub fn solid_mesh_snaps(
        &self,
        cursor_screen: iced::Point,
        view: PickView,
        aperture_px: f32,
        base: Option<glam::DVec3>,
        modes: crate::snap::SolidMeshSnapModes,
        clip: Option<&crate::snap::ViewportSnapClip>,
    ) -> Option<crate::snap::SnapResult> {
        let PickView { view_rot, eye, bounds } = view;
        if !modes.any() || (self.models.meshes.is_empty() && self.models.block_meshes.is_empty()) {
            return None;
        }
        if !(aperture_px.is_finite() && aperture_px > 0.0) {
            return None;
        }
        let cursor = [cursor_screen.x, cursor_screen.y];
        let mut query = SolidSnapQuery {
            cursor,
            view_rot,
            eye,
            bounds,
            aperture_px,
            base,
            modes,
            clip,
            best: None,
        };
        let aperture_rect = [
            cursor[0] - aperture_px,
            cursor[1] - aperture_px,
            cursor[0] + aperture_px,
            cursor[1] + aperture_px,
        ];
        let frustum = crate::scene::pick::interaction_index::ScreenRectFrustum::new(
            aperture_rect,
            view_rot,
            eye,
            bounds,
        );
        // Solids inside blocks draw as one placement per reference; the Model
        // view's mesh list holds them, in model space.
        let placed = (self.content_render_block_handle() == self.model_space_block_handle())
            .then(|| self.meshes_arc());
        let sets = self.models.meshes.iter().map(|(handle, set)| (*handle, set)).chain(
            placed
                .iter()
                .flat_map(|all| all.iter())
                .filter(|set| set.instance_transform.is_some())
                .filter_map(|set| Some((set.instance_handle.or(set.entity_handle())?, set.as_ref()))),
        );
        for (handle, set) in sets {
            if !frustum.aabb_intersects(
                [
                    set.world_aabb[0] as f64,
                    set.world_aabb[1] as f64,
                    set.z_aabb[0] as f64,
                ],
                [
                    set.world_aabb[2] as f64,
                    set.world_aabb[3] as f64,
                    set.z_aabb[1] as f64,
                ],
            ) {
                continue;
            }
            if let Some(snaps) = set.brep_snaps.as_deref().filter(|_| {
                modes.edge_nearest || modes.edge_perpendicular || modes.edge_centre
            }) {
                query.edges(set, snaps, handle);
            }
            if !(modes.face_nearest || (modes.face_perpendicular && base.is_some())) {
                continue;
            }
            let Some(lod) = set.geometry_lods().first() else {
                continue;
            };
            if lod.indices.len() < 3 {
                continue;
            }
            if let Some(bvh) = set.geometry_triangle_bvh(0) {
                use parry3d_f64::partitioning::TraversalAction;

                bvh.traverse(|node| {
                    let mins = node.mins();
                    let maxs = node.maxs();
                    let (lo, hi) = set_world_box(set, [mins.x, mins.y, mins.z], [maxs.x, maxs.y, maxs.z]);
                    if !frustum.aabb_intersects(lo, hi) {
                        return TraversalAction::Prune;
                    }
                    if let Some(tri_idx) = node.leaf_data() {
                        let start = (tri_idx as usize) * 3;
                        if let Some(tri) = lod.indices.get(start..start + 3) {
                            query.face_triangle(set, lod, tri, handle);
                        }
                    }
                    TraversalAction::Continue
                });
            } else {
                for tri in lod.indices.as_chunks::<3>().0 {
                    query.face_triangle(set, lod, tri, handle);
                }
            }
        }
        query.best.map(|(_, _, _, _, _, hit)| hit)
    }
}
