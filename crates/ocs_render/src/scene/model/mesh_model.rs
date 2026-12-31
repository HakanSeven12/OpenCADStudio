// Triangle mesh model — produced by the kernel Shell/Solid tessellation.
//
// Stored alongside WireModels in the scene; rendered by the mesh pipeline
// (wgpu TriangleList with depth test, flat normals).

/// Bundle of mesh tessellations at different sampling densities, picked
/// per frame by the render pipeline based on the projected pixel size of
/// `world_aabb`. Phase 3.4 LOD ladder:
///
/// | LOD | Source     | Use when projected diagonal |
/// |-----|------------|------------------------------|
/// | 0   | HIGH       | > 200 px                     |
/// | 1   | MID (½)    | 50–200 px                    |
/// | 2   | LOW (¼)    | < 50 px                      |
///
/// `lods[0]` is the full mesh every pick, snap, edit and measurement uses.
/// Levels 1 and 2 are display-only index buffers over its vertices
/// ([`MeshLodSet::display_lods`]); a missing level draws level 0.
pub use super::mass::MassProperties;
pub use crate::display::mesh_model::MeshModel;

/// The source of a mesh's view-dependent silhouette.
#[derive(Clone, Debug)]
pub struct CurvedGen {
    pub source: super::silhouette::SilhouetteSource,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MeshMetrics {
    pub vertices: usize,
    pub triangles: usize,
    pub surface_area: f64,
    pub volume: f64,
    pub centroid: [f64; 3],
    pub moment_of_inertia: [f64; 3],
    pub principal_directions: [f64; 9],
    pub principal_moments: [f64; 3],
    pub product_of_inertia: [f64; 3],
    pub radii_of_gyration: [f64; 3],
}

impl MeshMetrics {
    fn apply_mass_properties(&mut self, properties: MassProperties) {
        self.volume = properties.volume;
        self.centroid = properties.centroid;
        self.moment_of_inertia = properties.moment_of_inertia;
        self.principal_directions = properties.principal_directions;
        self.principal_moments = properties.principal_moments;
        self.product_of_inertia = properties.product_of_inertia;
        self.radii_of_gyration = properties.radii_of_gyration;
    }

    pub fn translate(&mut self, delta: [f64; 3]) {
        if self.volume > 1e-18 {
            self.apply_mass_properties(
                MassProperties {
                    volume: self.volume,
                    centroid: self.centroid,
                    moment_of_inertia: self.moment_of_inertia,
                    principal_directions: self.principal_directions,
                    principal_moments: self.principal_moments,
                    product_of_inertia: self.product_of_inertia,
                    radii_of_gyration: self.radii_of_gyration,
                }
                .translated(delta),
            );
        } else {
            for (at, by) in self.centroid.iter_mut().zip(delta) {
                *at += by;
            }
        }
    }
}

/// Mesh arrays are shared with block placements and display snapshots.
#[derive(Clone, Debug)]
pub enum MeshArray<T> {
    Owned(Vec<T>),
    Shared(std::sync::Arc<Vec<T>>),
}

impl<T> Default for MeshArray<T> {
    fn default() -> Self {
        Self::Owned(Vec::new())
    }
}

impl<T> From<Vec<T>> for MeshArray<T> {
    fn from(data: Vec<T>) -> Self {
        Self::Owned(data)
    }
}

impl<T> MeshArray<T> {
    fn share(&mut self) {
        if let Self::Owned(data) = self {
            *self = Self::Shared(std::sync::Arc::new(std::mem::take(data)));
        }
    }
}

impl<T> std::ops::Deref for MeshArray<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(data) => data,
            Self::Shared(data) => data,
        }
    }
}

impl<T: Clone> std::ops::DerefMut for MeshArray<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Owned(data) => data,
            Self::Shared(data) => std::sync::Arc::make_mut(data),
        }
    }
}

impl<'a, T> IntoIterator for &'a MeshArray<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut MeshArray<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// A solid's snap points from its B-rep ([`crate::scene::model::solid_model::brep_snaps`]).
#[derive(Clone, Debug, Default)]
pub struct BrepSnaps {
    /// Vertices, edge middles, circular edges' centres and quadrants, planar face centres.
    pub points: Vec<([f64; 3], crate::scene::model::wire_model::SnapHint)>,
    /// The circular edges as centre, unit normal and radius: the centre the cursor finds on a rim.
    pub circles: Vec<([f64; 3], [f64; 3], f64)>,
    /// How many of the mesh's edge vertices draw the B-rep's edges; isolines follow them.
    pub edge_verts: usize,
}

impl BrepSnaps {
    pub fn translate(&mut self, delta: [f64; 3]) {
        let moved = |p: &mut [f64; 3]| *p = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
        self.points.iter_mut().for_each(|(p, _)| moved(p));
        self.circles.iter_mut().for_each(|(c, _, _)| moved(c));
    }

    pub fn extend(&mut self, other: BrepSnaps) {
        self.points.extend(other.points);
        self.circles.extend(other.circles);
        self.edge_verts += other.edge_verts;
    }
}

/// The 3D objects a view draws. A list that changes shares the objects that
/// stay with the one before it.
pub type MeshList = Vec<std::sync::Arc<MeshLodSet>>;

#[derive(Clone, Debug)]
pub struct MeshLodSet {
    pub lods: MeshArray<MeshModel>,
    /// Cached triangle BVHs (`parry3d_f64::partitioning::Bvh`) aligned with
    /// `lods` for fast 3D raycast picking and face snapping.
    pub triangle_bvhs: std::sync::Arc<[std::sync::OnceLock<parry3d_f64::partitioning::Bvh>]>,
    /// Fully resolved display/export layer for this placement. Geometry and
    /// instance sources remain shared and placement-independent.
    pub effective_layer: Option<std::sync::Arc<str>>,
    /// The placement is ground the drawing lies on (`scene::backdrop`).
    pub backdrop: bool,
    /// Effective AcDbMaterial resolved from entity/layer/INSERT inheritance.
    /// Geometry remains usable when it is absent; the renderer then keeps the
    /// per-mesh entity colour.
    pub material: Option<super::material_model::MeshMaterial>,
    /// Face-level ACIS material overrides, resolved from each LOD's
    /// `triangle_material_handles`. Only handles actually referenced by the
    /// tessellation are retained.
    pub face_materials:
        rustc_hash::FxHashMap<document::Handle, super::material_model::MeshMaterial>,
    /// Effective AcDbVisualStyle override resolved from the entity's full,
    /// face and edge style handles.
    pub visual_style: Option<super::visual_style_model::MeshVisualStyle>,
    /// True only when every source face produced triangles. False keeps
    /// downstream solid-edit code from treating a display-only partial shell
    /// as a closed, valid solid.
    pub complete: bool,
    /// Feature-edge line list (LOD-independent): pairs of endpoints, high half
    /// of the double-single. Populated for ACIS solids (the B-rep face-boundary
    /// edges) so their wireframe shows real edges rather than the triangulation.
    /// Empty for plain meshes — those fall back to triangle edges at batch time.
    pub edge_verts: MeshArray<[f32; 3]>,
    /// Low residual paired with `edge_verts`.
    pub edge_verts_low: MeshArray<[f32; 3]>,
    /// A colour of its own for each of `edge_verts`, where the B-rep edge
    /// carries one; shorter or empty when none do.
    pub edge_vert_colors: Vec<Option<[f32; 4]>>,
    /// Kernel sources for per-frame silhouettes.
    pub curved_gens: MeshArray<CurvedGen>,
    /// Geometry measurements calculated once from the highest available LOD.
    /// Properties can read these without re-parsing or re-tessellating ACIS on
    /// the UI thread.
    pub metrics: MeshMetrics,
    /// What the B-rep this mesh was made from offers to snap to, worked out while it was meshed
    /// so snapping never reads the body again; `None` where the mesh came from no B-rep. WCS,
    /// but a block placement ([`Self::instance_transform`]) shares its definition's.
    pub brep_snaps: Option<std::sync::Arc<BrepSnaps>>,
    /// World XY AABB `[min_x, min_y, max_x, max_y]` of the mesh — used
    /// by the per-frame LOD selector to compute the projected pixel
    /// diagonal.
    pub world_aabb: [f32; 4],
    /// World Z extent `[min_z, max_z]`. With `world_aabb` this is the full 3D
    /// box, which the pick path projects to a screen rect to skip solids whose
    /// footprint isn't under the cursor (O(solids) instead of ray-testing every
    /// triangle). `verts` carry only the high half of the double-single
    /// position, so the bound is f32-precise — fine for a conservative cull.
    pub z_aabb: [f32; 2],
    /// Immutable block-local geometry shared by every INSERT instance of this
    /// block entity. Top-level meshes leave this empty.
    pub instance_source: Option<std::sync::Arc<MeshInstanceSource>>,
    /// Accumulated block-local → world transform for this rendered instance.
    pub instance_transform: Option<document::types::Transform>,
    /// Parent INSERT selected for this rendered block instance.
    pub instance_handle: Option<document::Handle>,
    /// The INSERTs this rendered block instance is placed through, from the
    /// one in the drawing down to the one whose block holds the object.
    pub instance_path: std::sync::Arc<[document::Handle]>,
    /// Effective colour after INSERT inheritance, without copying the mesh.
    pub instance_color: Option<[f32; 4]>,
    /// Colour of the edge and silhouette lines when it differs from the
    /// faces': colour 7 drawn against the background it sits on.
    pub edge_color: Option<[f32; 4]>,
    /// Lineweight of the edges in display pixels after INSERT inheritance, for
    /// a mesh placed by a block. Other meshes take their entity's.
    pub edge_weight_px: Option<f32>,
    /// Precise world bounds used by the interaction index.
    pub instance_aabb: Option<[f64; 6]>,
    /// Lazily cached exact f64 world bounds for top-level meshes so repeated
    /// raycasts don't rescan every vertex on every click/hover.
    pub cached_interaction_aabb: std::sync::Arc<std::sync::OnceLock<Option<[f64; 6]>>>,
    /// Display LODs 1 and 2 over `lods[0]`'s vertices ([`simplified_lods`]).
    /// Shared, so cloning a set does not copy them.
    pub display_lods: std::sync::Arc<[DisplayLod]>,
}

/// A coarser triangle list over a mesh's own vertex buffer: drawn in place
/// of the full triangles when the mesh is small on screen, never picked.
#[derive(Clone, Debug, Default)]
pub struct DisplayLod {
    pub indices: Vec<u32>,
    /// Aligned with `indices` triplets when the source mesh has them.
    pub triangle_material_handles: Vec<Option<document::Handle>>,
    pub triangle_colors: Vec<Option<[f32; 4]>>,
    /// Vertex and triangle counts of the mesh it was made from: a level whose
    /// source has since been re-tessellated no longer applies.
    pub source: (usize, usize),
}

#[derive(Clone, Debug)]
pub struct MeshInstanceSource {
    pub handle: document::Handle,
    pub lods: MeshArray<MeshModel>,
    pub triangle_bvhs: std::sync::Arc<[std::sync::OnceLock<parry3d_f64::partitioning::Bvh>]>,
    pub edge_verts: MeshArray<[f32; 3]>,
    pub edge_verts_low: MeshArray<[f32; 3]>,
    pub curved_gens: MeshArray<CurvedGen>,
    /// The display LODs of `lods[0]`, shared by every placement of this
    /// geometry (see [`MeshLodSet::display_lods`]).
    pub display_lods: std::sync::Arc<[DisplayLod]>,
    /// For what a clipped block leaves of the solid (`mesh_cut`).
    pub cut: Option<CutSolid>,
}

impl MeshInstanceSource {
    /// Tells this geometry from that of any other source.
    pub fn key(&self) -> u64 {
        self.cut.as_ref().map_or(self.handle.value(), |cut| cut.key)
    }
}

/// What tells the part of a solid that a clipped block shows from the solid.
#[derive(Clone, Debug)]
pub struct CutSolid {
    pub key: u64,
    /// The box of the whole solid, which its textures are laid out over.
    pub whole: [[f32; 3]; 2],
    /// Where its faces end at the cut, as pairs of ends (high halves): lines for a view
    /// that paints the faces.
    pub border: Vec<[f32; 3]>,
    /// Low residual paired with `border`.
    pub border_low: Vec<[f32; 3]>,
    /// Whether the solid has edges of its own, though none of them may be left.
    pub had_edges: bool,
}

pub fn new_triangle_bvh_slots(
    count: usize,
) -> std::sync::Arc<[std::sync::OnceLock<parry3d_f64::partitioning::Bvh>]> {
    (0..count)
        .map(|_| std::sync::OnceLock::new())
        .collect::<Vec<_>>()
        .into()
}

pub fn build_mesh_triangle_bvh(mesh: &MeshModel) -> parry3d_f64::partitioning::Bvh {
    use parry3d_f64::bounding_volume::Aabb;
    use parry3d_f64::math::Vector;
    use parry3d_f64::partitioning::Bvh;

    let tri_count = mesh.indices.len() / 3;
    if tri_count == 0 || mesh.verts.is_empty() {
        return Bvh::new();
    }
    let vert = |idx: usize| -> Option<Vector> {
        let hi = *mesh.verts.get(idx)?;
        let low = mesh.verts_low.get(idx).copied().unwrap_or([0.0; 3]);
        let p = Vector::new(
            hi[0] as f64 + low[0] as f64,
            hi[1] as f64 + low[1] as f64,
            hi[2] as f64 + low[2] as f64,
        );
        p.is_finite().then_some(p)
    };
    let leaves = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(tri_idx, tri)| {
            let a = vert(tri[0] as usize)?;
            let b = vert(tri[1] as usize)?;
            let c = vert(tri[2] as usize)?;
            let mins = a.min(b).min(c);
            let maxs = a.max(b).max(c);
            Some((tri_idx, Aabb::new(mins, maxs)))
        });
    triangle_bvh_from_leaves(leaves.collect())
}

/// BVH whose leaf ids are the triangle indices. parry's `Bvh::from_iter`
/// only builds one- and two-leaf trees whose ids are 0 / 0 and 1 (other ids
/// panic with "key not present" – e.g. when non-finite triangles were
/// skipped), so such tiny trees are built leaf by leaf.
fn triangle_bvh_from_leaves(
    leaves: Vec<(usize, parry3d_f64::bounding_volume::Aabb)>,
) -> parry3d_f64::partitioning::Bvh {
    use parry3d_f64::partitioning::{Bvh, BvhBuildStrategy};

    if leaves.len() <= 2 && leaves.iter().enumerate().any(|(i, (id, _))| i != *id) {
        let mut bvh = Bvh::new();
        for (id, aabb) in leaves {
            bvh.insert(aabb, id as u32);
        }
        return bvh;
    }
    Bvh::from_iter(BvhBuildStrategy::Binned, leaves)
}

/// 3D bounds of every LOD's vertices: `([min_x, min_y, max_x, max_y], [min_z, max_z])`.
pub fn compute_mesh_aabb(lods: &[MeshModel]) -> ([f32; 4], [f32; 2]) {
    let (mut min_x, mut min_y, mut min_z) = (f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y, mut max_z) =
        (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for lod in lods {
        for &[x, y, z] in &lod.verts {
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                continue;
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            min_z = min_z.min(z);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            max_z = max_z.max(z);
        }
    }
    ([min_x, min_y, max_x, max_y], [min_z, max_z])
}

fn compute_mesh_metrics(lods: &[MeshModel]) -> MeshMetrics {
    let Some(mesh) = lods.iter().find(|mesh| !mesh.indices.is_empty()) else {
        return MeshMetrics::default();
    };
    let positions: Vec<[f64; 3]> = mesh
        .verts
        .iter()
        .enumerate()
        .map(|(index, high)| {
            let low = mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
            [0, 1, 2].map(|k| high[k] as f64 + low[k] as f64)
        })
        .collect();
    let triangles: Vec<[usize; 3]> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .collect();
    let surface = super::mass::surface_properties(&positions, &triangles);
    let mut metrics = MeshMetrics {
        vertices: mesh.verts.len(),
        triangles: mesh.indices.len() / 3,
        surface_area: surface.map_or(0.0, |value| value.0),
        centroid: surface.map_or([0.0; 3], |value| value.1),
        ..MeshMetrics::default()
    };
    if let Some(properties) = MassProperties::of_mesh(&positions, &triangles) {
        metrics.apply_mass_properties(properties);
    }
    metrics
}

impl MeshLodSet {
    pub fn apply_mass_properties(&mut self, properties: MassProperties) {
        self.metrics.apply_mass_properties(properties);
    }

    /// Build a set from its LODs, computing the 3D AABB.
    pub fn from_lods(lods: Vec<MeshModel>) -> Self {
        let (world_aabb, z_aabb) = compute_mesh_aabb(&lods);
        let metrics = compute_mesh_metrics(&lods);
        let triangle_bvhs = new_triangle_bvh_slots(lods.len());
        Self {
            lods: lods.into(),
            triangle_bvhs,
            effective_layer: None,
            backdrop: false,
            material: None,
            face_materials: rustc_hash::FxHashMap::default(),
            visual_style: None,
            complete: true,
            edge_verts: Default::default(),
            edge_verts_low: Default::default(),
            edge_vert_colors: Vec::new(),
            curved_gens: Default::default(),
            metrics,
            brep_snaps: None,
            world_aabb,
            z_aabb,
            instance_source: None,
            instance_transform: None,
            instance_handle: None,
            instance_path: Default::default(),
            instance_color: None,
            edge_color: None,
            edge_weight_px: None,
            instance_aabb: None,
            cached_interaction_aabb: Default::default(),
            display_lods: Default::default(),
        }
    }

    /// Builds display LODs 1 and 2 from `lods[0]` (desktop only; the web
    /// build draws every mesh at full detail).
    pub fn build_display_lods(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mesh) = self.lods.first() {
            self.display_lods = simplified_lods(mesh).into();
        }
    }

    /// Display LOD `level` (1 or 2) when it still matches the mesh it was
    /// built from.
    ///
    /// A placement of shared geometry holds no mesh of its own: its levels
    /// are the ones of the geometry it places.
    pub fn display_lod(&self, level: usize) -> Option<&DisplayLod> {
        let (lods, mesh) = match (&self.instance_source, self.lods.first()) {
            (_, Some(mesh)) => (&self.display_lods, mesh),
            (Some(source), None) => (&source.display_lods, source.lods.first()?),
            (None, None) => return None,
        };
        let lod = lods.get(level.checked_sub(1)?)?;
        (lod.source == (mesh.verts.len(), mesh.indices.len() / 3)).then_some(lod)
    }

    /// Wrap a single MeshModel as a one-LOD set. Used by interactive
    /// commands that only produce one tessellation (e.g. the kernel-based
    /// BOX/CYLINDER creation). The LOD selector will pick slot 0 for
    /// every zoom level.
    pub fn from_single(mesh: MeshModel) -> Self {
        Self::from_lods(vec![mesh])
    }

    /// Recompute `world_aabb` / `z_aabb` after the LODs' vertices were rewritten
    /// (relative-to-eye re-split, INSERT transform).
    pub fn recompute_aabb(&mut self) {
        let (xy, z) = compute_mesh_aabb(&self.lods);
        self.world_aabb = xy;
        self.z_aabb = z;
        self.triangle_bvhs = new_triangle_bvh_slots(self.lods.len());
        self.cached_interaction_aabb = Default::default();
    }

    pub fn prepare_instance_source(&mut self, handle: document::Handle) {
        self.prepare_source(handle, None);
    }

    /// [`Self::prepare_instance_source`] for a part of the solid `handle`.
    pub fn prepare_cut_source(&mut self, handle: document::Handle, cut: CutSolid) {
        self.prepare_source(handle, Some(cut));
    }

    fn prepare_source(&mut self, handle: document::Handle, cut: Option<CutSolid>) {
        if self.triangle_bvhs.len() != self.lods.len() {
            self.triangle_bvhs = new_triangle_bvh_slots(self.lods.len());
        }
        self.lods.share();
        self.edge_verts.share();
        self.edge_verts_low.share();
        self.curved_gens.share();
        self.instance_source = Some(std::sync::Arc::new(MeshInstanceSource {
            handle,
            lods: self.lods.clone(),
            triangle_bvhs: self.triangle_bvhs.clone(),
            edge_verts: self.edge_verts.clone(),
            edge_verts_low: self.edge_verts_low.clone(),
            curved_gens: self.curved_gens.clone(),
            display_lods: self.display_lods.clone(),
            cut,
        }));
        self.instance_transform = None;
        self.instance_handle = None;
        self.instance_color = None;
        self.instance_aabb = None;
    }

    pub fn geometry_lods(&self) -> &[MeshModel] {
        self.instance_source
            .as_ref()
            .map_or(self.lods.as_slice(), |source| source.lods.as_slice())
    }

    pub fn geometry_triangle_bvh(&self, lod_index: usize) -> Option<&parry3d_f64::partitioning::Bvh> {
        let (lods, bvhs) = match &self.instance_source {
            Some(source) => (source.lods.as_slice(), &source.triangle_bvhs),
            None => (self.lods.as_slice(), &self.triangle_bvhs),
        };
        let mesh = lods.get(lod_index)?;
        let lock = bvhs.get(lod_index)?;
        Some(lock.get_or_init(|| build_mesh_triangle_bvh(mesh)))
    }

    pub fn geometry_edges(&self) -> (&[[f32; 3]], &[[f32; 3]]) {
        self.instance_source.as_ref().map_or(
            (self.edge_verts.as_slice(), self.edge_verts_low.as_slice()),
            |source| {
                (
                    source.edge_verts.as_slice(),
                    source.edge_verts_low.as_slice(),
                )
            },
        )
    }

    /// The lines that a click finds and that light up when it is selected: its edges, or
    /// where its faces end when a clipped block left none of those.
    pub fn outline_edges(&self) -> (&[[f32; 3]], &[[f32; 3]]) {
        match (self.geometry_edges(), self.cut()) {
            ((edges, _), Some(cut)) if edges.len() < 2 => (&cut.border, &cut.border_low),
            (edges, _) => edges,
        }
    }

    /// What a clipped block left of the solid, when it cut it.
    pub fn cut(&self) -> Option<&CutSolid> {
        self.instance_source.as_ref()?.cut.as_ref()
    }

    /// Whether it has edges of its own, so its triangles are none, though a cut may have
    /// left nothing of them.
    pub fn has_edges(&self) -> bool {
        self.geometry_edges().0.len() >= 2 || self.cut().is_some_and(|cut| cut.had_edges)
    }

    pub fn entity_handle(&self) -> Option<document::Handle> {
        self.instance_handle.or_else(|| {
            self.lods
                .first()
                .and_then(|mesh| mesh.name.parse::<u64>().ok())
                .map(document::Handle::new)
        })
    }

    pub fn display_color(&self) -> Option<[f32; 4]> {
        self.instance_color.or_else(|| {
            self.geometry_lods()
                .iter()
                .find(|mesh| !mesh.indices.is_empty())
                .map(|mesh| mesh.color)
        })
    }

    /// The material and the colour a triangle shows, by the lists that name them for each
    /// triangle of a mesh, or of a display level of it.
    pub fn triangle_look(
        &self,
        materials: &[Option<document::Handle>],
        colors: &[Option<[f32; 4]>],
        triangle: usize,
    ) -> (Option<&super::material_model::MeshMaterial>, [f32; 4]) {
        let material = materials
            .get(triangle)
            .copied()
            .flatten()
            .and_then(|handle| self.face_materials.get(&handle))
            .or(self.material.as_ref());
        let color = colors.get(triangle).copied().flatten().unwrap_or_else(|| {
            let of_the_object = || self.display_color().unwrap_or([0.7, 0.7, 0.7, 1.0]);
            material.map_or_else(of_the_object, |material| material.diffuse)
        });
        let style = self.visual_style.as_ref();
        (material, style.map_or(color, |style| style.face_color(color)))
    }

    /// [`Self::triangle_look`] of a triangle of the whole mesh.
    pub fn face_look(
        &self,
        triangle: usize,
    ) -> (Option<&super::material_model::MeshMaterial>, [f32; 4]) {
        let (materials, colors) = self.geometry_lods().first().map_or_else(
            || (&[][..], &[][..]),
            |mesh| (&mesh.triangle_material_handles[..], &mesh.triangle_colors[..]),
        );
        self.triangle_look(materials, colors, triangle)
    }
}

/// Meshes below this many triangles keep a single LOD: simplifying them
/// saves less than the extra index buffers cost.
pub const MIN_LOD_TRIANGLES: usize = 2048;

/// Display LODs 1 and 2 of `mesh`: as few triangles as keep within 0.5%
/// and 2% of the mesh's size of its surface, over the same vertex buffer
/// (same vertices and normals, fewer triangles). Level 1 is drawn below
/// 200 pixels and level 2 below 50 (`LOD_THRESHOLDS`), so either stays
/// within about a pixel of the full mesh where it is drawn.
///
/// Solid tessellations split vertices per triangle, so corners are first
/// welded by position for the simplifier to see one surface; each kept
/// corner then goes back to the copy whose normal best fits its triangle,
/// so creases keep their own shading. Triangles are simplified per
/// (material, colour) group with each group's border locked, so faces of
/// different appearance keep their shared boundary and the per-triangle
/// attributes stay aligned. A level that would not drop at least a tenth of
/// the triangles is left out.
#[cfg(not(target_arch = "wasm32"))]
pub fn simplified_lods(mesh: &MeshModel) -> Vec<DisplayLod> {
    let triangles = mesh.indices.len() / 3;
    if triangles < MIN_LOD_TRIANGLES
        || mesh.verts.is_empty()
        || mesh.indices.iter().any(|&i| i as usize >= mesh.verts.len())
    {
        return Vec::new();
    }
    // `weld[i]` is the first vertex at vertex i's position; `copies` lists
    // every vertex grouped by that welded one. The simplifier gets only the
    // welded positions (`dense`): copies left in its buffer at the same
    // place would read as seams it may not collapse.
    let mut first_at = rustc_hash::FxHashMap::default();
    let weld: Vec<u32> = mesh
        .verts
        .iter()
        .enumerate()
        .map(|(i, v)| *first_at.entry(v.map(f32::to_bits)).or_insert(i as u32))
        .collect();
    drop(first_at);
    let mut dense_of = vec![u32::MAX; mesh.verts.len()];
    let mut dense: Vec<u32> = Vec::new();
    for (i, &w) in weld.iter().enumerate() {
        if w as usize == i {
            dense_of[i] = dense.len() as u32;
            dense.push(w);
        }
    }
    let positions: Vec<[f32; 3]> = dense.iter().map(|&i| mesh.verts[i as usize]).collect();
    let mut copies: Vec<u32> = (0..mesh.verts.len() as u32).collect();
    copies.sort_unstable_by_key(|&i| weld[i as usize]);
    let copies_of = |welded: u32| {
        let low = copies.partition_point(|&i| weld[i as usize] < welded);
        let high = copies.partition_point(|&i| weld[i as usize] <= welded);
        &copies[low..high]
    };
    let has_normals = mesh.normals.len() == mesh.verts.len();
    let unweld = |triangle: &[u32]| -> [u32; 3] {
        let p = |i: u32| glam::Vec3::from(mesh.verts[i as usize]);
        let facing = (p(triangle[1]) - p(triangle[0])).cross(p(triangle[2]) - p(triangle[0]));
        [0, 1, 2].map(|corner| {
            let welded = triangle[corner];
            if !has_normals {
                return welded;
            }
            copies_of(welded)
                .iter()
                .copied()
                .max_by(|a, b| {
                    let fit = |i: u32| glam::Vec3::from(mesh.normals[i as usize]).dot(facing);
                    fit(*a).total_cmp(&fit(*b))
                })
                .unwrap_or(welded)
        })
    };
    let materials = mesh.triangle_material_handles.len() == triangles;
    let colors = mesh.triangle_colors.len() == triangles;
    let key = |t: usize| {
        (
            materials.then(|| mesh.triangle_material_handles[t]).flatten(),
            colors
                .then(|| mesh.triangle_colors[t].map(|c| c.map(f32::to_bits)))
                .flatten(),
        )
    };
    let mut groups: Vec<(usize, Vec<u32>)> = Vec::new();
    let mut slot = rustc_hash::FxHashMap::default();
    for (t, triangle) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let at = *slot.entry(key(t)).or_insert_with(|| {
            groups.push((t, Vec::new()));
            groups.len() - 1
        });
        groups[at]
            .1
            .extend(triangle.iter().map(|&i| dense_of[weld[i as usize] as usize]));
    }
    let mut lods = Vec::new();
    let mut previous = triangles;
    for target_error in [0.005_f32, 0.02] {
        let mut lod = DisplayLod {
            source: (mesh.verts.len(), triangles),
            ..DisplayLod::default()
        };
        for (first, indices) in &groups {
            // No triangle count to stop at: the error bound alone decides.
            let kept = meshopt::simplify::simplify_decoder(
                indices,
                &positions,
                3,
                target_error,
                meshopt::SimplifyOptions::LockBorder,
                None,
            );
            let count = kept.len() / 3;
            lod.indices
                .extend(kept.as_chunks::<3>().0.iter().flat_map(|triangle| {
                    unweld(&triangle.map(|d| dense[d as usize]))
                }));
            if materials {
                lod.triangle_material_handles
                    .extend(std::iter::repeat_n(mesh.triangle_material_handles[*first], count));
            }
            if colors {
                lod.triangle_colors
                    .extend(std::iter::repeat_n(mesh.triangle_colors[*first], count));
            }
        }
        let count = lod.indices.len() / 3;
        if count * 10 > previous * 9 {
            break;
        }
        previous = count;
        lods.push(lod);
    }
    lods
}

/// Max B-rep edge pairs read from one solid for snapping. Curved-edge
/// tessellations fan out into thousands of joints; the cap keeps the
/// interaction index and the per-move snap scan bounded.
pub const MAX_SOLID_SNAP_EDGES: usize = 2048;

/// Distinct B-rep edge segments from a high/low double-single line list
/// (mesh `edge_verts` pairs + `edge_verts_low`), feeding solid vertex
/// (endpoints) and edge-midpoint (centres) snaps.
///
/// Degenerate (zero-length) and non-finite pairs are dropped, and identical
/// pairs collapse regardless of endpoint order. Past the cap the output is
/// stride-sampled so coverage degrades gracefully instead of dropping every
/// edge past some cutoff.
pub fn solid_edge_segments(
    edge_verts: &[[f32; 3]],
    edge_verts_low: &[[f32; 3]],
) -> Vec<(glam::DVec3, glam::DVec3)> {
    fn point(high: [f32; 3], low: [f32; 3]) -> Option<glam::DVec3> {
        let p = glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        );
        p.is_finite().then_some(p)
    }
    fn key(p: &glam::DVec3) -> [u64; 3] {
        [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for index in 0..edge_verts.len() / 2 {
        let high = [edge_verts[2 * index], edge_verts[2 * index + 1]];
        let low = [
            edge_verts_low.get(2 * index).copied().unwrap_or([0.0; 3]),
            edge_verts_low
                .get(2 * index + 1)
                .copied()
                .unwrap_or([0.0; 3]),
        ];
        let (Some(a), Some(b)) = (point(high[0], low[0]), point(high[1], low[1])) else {
            continue;
        };
        if a.distance_squared(b) <= 1e-12 {
            continue;
        }
        let (ka, kb) = (key(&a), key(&b));
        let ordered = if ka <= kb { (ka, kb) } else { (kb, ka) };
        if !seen.insert(ordered) {
            continue;
        }
        out.push((a, b));
    }
    if out.len() > MAX_SOLID_SNAP_EDGES {
        let step = out.len().div_ceil(MAX_SOLID_SNAP_EDGES);
        out = out.into_iter().step_by(step).collect();
    }
    out
}

#[cfg(test)]
mod triangle_bvh_tests {
    use super::triangle_bvh_from_leaves;
    use parry3d_f64::bounding_volume::Aabb;
    use parry3d_f64::math::Vector;

    fn aabb(x: f64) -> Aabb {
        Aabb::new(Vector::new(x, 0.0, 0.0), Vector::new(x + 1.0, 1.0, 1.0))
    }

    fn hits(leaves: Vec<(usize, Aabb)>, query: Aabb) -> Vec<u32> {
        let bvh = triangle_bvh_from_leaves(leaves);
        let mut out: Vec<u32> = bvh.intersect_aabb(&query).collect();
        out.sort_unstable();
        out
    }

    /// One or two remaining triangles with ids other than 0 / 0 and 1 used to
    /// panic inside parry ("key not present").
    #[test]
    fn one_or_two_leaves_keep_their_triangle_ids() {
        let all = Aabb::new(Vector::new(-100.0, -1.0, -1.0), Vector::new(100.0, 2.0, 2.0));
        assert_eq!(hits(vec![(2, aabb(20.0))], all), vec![2]);
        assert_eq!(hits(vec![(1, aabb(10.0)), (3, aabb(30.0))], all), vec![1, 3]);
        assert_eq!(hits(vec![(0, aabb(0.0)), (1, aabb(10.0))], all), vec![0, 1]);
        let near = Aabb::new(Vector::new(29.5, 0.2, 0.2), Vector::new(30.5, 0.8, 0.8));
        assert_eq!(hits(vec![(1, aabb(10.0)), (3, aabb(30.0))], near), vec![3]);
    }
}

#[cfg(test)]
mod solid_snap_tests {
    use super::solid_edge_segments;

    fn pt(x: f32, y: f32, z: f32) -> [f32; 3] {
        [x, y, z]
    }

    #[test]
    fn shared_corners_keep_both_segments() {
        // Two edges sharing the corner (1,0,0): both pairs survive, the
        // corner itself dedups later at attach time, not here.
        let edges = vec![
            pt(0.0, 0.0, 0.0),
            pt(1.0, 0.0, 0.0),
            pt(1.0, 0.0, 0.0),
            pt(1.0, 1.0, 0.0),
        ];
        let low = vec![[0.0f32; 3]; 4];
        let segs = solid_edge_segments(&edges, &low);
        assert_eq!(segs.len(), 2, "shared corner collapsed segments: {segs:?}");
    }

    #[test]
    fn degenerate_and_non_finite_pairs_are_dropped() {
        let edges = vec![
            pt(0.0, 0.0, 0.0),
            pt(f32::NAN, 0.0, 0.0),
            pt(1.0, 0.0, 0.0),
            pt(1.0, 0.0, 0.0), // degenerate: zero length
            pt(2.0, 0.0, 0.0),
            pt(3.0, 0.0, f32::INFINITY),
            pt(4.0, 0.0, 0.0),
            pt(5.0, 0.0, 0.0),
        ];
        let low = vec![[0.0f32; 3]; 8];
        let segs = solid_edge_segments(&edges, &low);
        assert_eq!(segs.len(), 1, "expected only the valid pair: {segs:?}");
        assert!(segs[0].0.is_finite() && segs[0].1.is_finite());
    }

    #[test]
    fn output_is_capped_with_coverage() {
        let mut edges = Vec::new();
        for k in 0..2200 {
            let x = 100.0 + k as f32;
            edges.push(pt(x, 0.0, 0.0));
            edges.push(pt(x, 1.0, 0.0));
        }
        let low = vec![[0.0f32; 3]; 4400];
        let segs = solid_edge_segments(&edges, &low);
        assert!(
            segs.len() <= super::MAX_SOLID_SNAP_EDGES,
            "cap exceeded: {}",
            segs.len()
        );
        assert!(
            segs.len() >= super::MAX_SOLID_SNAP_EDGES / 2,
            "stride sampling dropped too much coverage: {}",
            segs.len()
        );
        // The first pair survives sampling (index 0 is kept).
        assert_eq!(segs[0].0, glam::DVec3::new(100.0, 0.0, 0.0));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod lod_tests {
    use super::{simplified_lods, MeshLodSet, MeshModel};

    fn mesh_of(body: &ocs_solid::model::Brep) -> MeshModel {
        let mesh = crate::scene::model::solid_model::tessellate(
            body,
            crate::scene::model::solid_model::DisplayTolerance::new(0.05),
        )
        .unwrap();
        MeshModel {
            name: "1".into(),
            verts: mesh
                .positions
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                .collect(),
            verts_low: Vec::new(),
            normals: mesh
                .normals
                .iter()
                .map(|n| [n[0] as f32, n[1] as f32, n[2] as f32])
                .collect(),
            indices: mesh
                .triangles
                .iter()
                .flat_map(|t| t.map(|i| i as u32))
                .collect(),
            triangle_material_handles: Vec::new(),
            triangle_colors: Vec::new(),
            color: [1.0; 4],
            selected: false,
        }
    }

    /// Worst distance of a triangle's centroid off the exact surface, where
    /// `off` measures a point's distance from it.
    fn worst(mesh: &MeshModel, indices: &[u32], off: impl Fn(glam::DVec3) -> f64) -> f64 {
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let p = |i: u32| glam::DVec3::from(mesh.verts[i as usize].map(f64::from));
                off((p(t[0]) + p(t[1]) + p(t[2])) / 3.0)
            })
            .fold(0.0, f64::max)
    }

    /// Pixels `error` comes to where a level is drawn: at most `below`
    /// pixels across the mesh's box (`LOD_THRESHOLDS`).
    fn pixels(mesh: &MeshModel, error: f64, below: f64) -> f64 {
        let (mut min, mut max) = (glam::DVec3::INFINITY, glam::DVec3::NEG_INFINITY);
        for v in &mesh.verts {
            let v = glam::DVec3::from(v.map(f64::from));
            (min, max) = (min.min(v), max.max(v));
        }
        error / (max - min).length() * below
    }

    /// Each level is coarser than the one before and stays within about a
    /// pixel of the surface where it is drawn.
    #[test]
    fn a_sphere_simplifies_to_coarser_levels_within_about_a_pixel() {
        let body = ocs_solid::model::make_sphere([0.0; 3], 10.0).unwrap();
        let mesh = mesh_of(&body);
        let lods = simplified_lods(&mesh);
        assert_eq!(lods.len(), 2);
        let full = mesh.indices.len() / 3;
        let off = |p: glam::DVec3| (p.length() - 10.0).abs();
        let base = worst(&mesh, &mesh.indices, off);
        let mut previous = full;
        for (lod, below) in lods.iter().zip([200.0, 50.0]) {
            let count = lod.indices.len() / 3;
            assert!(count < previous, "{count} of {previous} triangles");
            previous = count;
            assert_eq!(lod.source, (mesh.verts.len(), full));
            let error = worst(&mesh, &lod.indices, off);
            let pixels = pixels(&mesh, error, below);
            assert!(pixels < 1.5, "{error} vs {base}: {pixels} px");
        }
    }

    /// A long post is mostly a smooth side: within about a pixel where it
    /// is drawn, its first level needs a small part of its triangles, not
    /// half of them.
    #[test]
    fn a_long_post_keeps_a_small_part_of_its_triangles_at_level_one() {
        let (radius, height) = (61.0, 2200.0);
        let body = ocs_solid::model::make_cylinder([0.0; 3], radius, height).unwrap();
        let mesh = mesh_of(&body);
        let lods = simplified_lods(&mesh);
        assert!(!lods.is_empty());
        let full = mesh.indices.len() / 3;
        let count = lods[0].indices.len() / 3;
        assert!(count * 10 < full, "{count} of {full} triangles");
        let off = |p: glam::DVec3| {
            let side = (glam::DVec2::new(p.x, p.y).length() - radius).abs();
            side.min(p.z.abs()).min((p.z - height).abs())
        };
        let base = worst(&mesh, &mesh.indices, off);
        let error = worst(&mesh, &lods[0].indices, off);
        let pixels = pixels(&mesh, error, 200.0);
        assert!(pixels < 1.5, "{error} vs {base}: {pixels} px");
    }

    /// A block reference places shared geometry and holds no mesh of its
    /// own: the levels it draws are the ones of the geometry it places.
    #[test]
    fn a_placement_draws_the_levels_of_the_geometry_it_places() {
        let body = ocs_solid::model::make_sphere([0.0; 3], 10.0).unwrap();
        let mut solid = MeshLodSet::from_single(mesh_of(&body));
        solid.build_display_lods();
        solid.prepare_instance_source(document::Handle::new(7));
        let mut placed = solid.clone();
        placed.lods.clear();
        placed.display_lods = Default::default();
        placed.instance_transform = Some(document::types::Transform::identity());
        for level in [1, 2] {
            let own = solid.display_lod(level).expect("the solid has the level");
            let drawn = placed
                .display_lod(level)
                .unwrap_or_else(|| panic!("the placement has no level {level}"));
            assert_eq!(drawn.indices, own.indices, "level {level}");
        }
        assert!(placed.display_lod(0).is_none());
        assert!(placed.display_lod(3).is_none());
    }

    #[test]
    fn a_torus_keeps_each_colour_group_and_its_attributes_aligned() {
        let body = ocs_solid::model::make_torus([0.0; 3], 20.0, 5.0).unwrap();
        let mut mesh = mesh_of(&body);
        // Colour by side of the YZ plane: two groups sharing a boundary.
        let red = Some([1.0, 0.0, 0.0, 1.0]);
        mesh.triangle_colors = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| (mesh.verts[t[0] as usize][0] > 0.0).then_some(red).flatten())
            .collect();
        let lods = simplified_lods(&mesh);
        assert!(!lods.is_empty());
        let full = mesh.indices.len() / 3;
        let off = |p: glam::DVec3| {
            let ring = glam::DVec2::new(p.x, p.y).length() - 20.0;
            (glam::DVec2::new(ring, p.z).length() - 5.0).abs()
        };
        let base = worst(&mesh, &mesh.indices, off);
        for (lod, below) in lods.iter().zip([200.0, 50.0]) {
            let count = lod.indices.len() / 3;
            assert!(count * 10 <= full * 9, "{count} of {full}");
            assert_eq!(lod.triangle_colors.len(), count);
            assert!(lod.triangle_material_handles.is_empty());
            let error = worst(&mesh, &lod.indices, off);
            let pixels = pixels(&mesh, error, below);
            assert!(pixels < 1.5, "{error} vs {base}: {pixels} px");
            // Every triangle keeps its group's colour: no red triangle
            // wholly on the uncoloured side, nor the other way round.
            for (t, colour) in lod.indices.as_chunks::<3>().0.iter().zip(&lod.triangle_colors) {
                let xs = [t[0], t[1], t[2]].map(|i| mesh.verts[i as usize][0]);
                if colour.is_some() {
                    assert!(xs.iter().any(|x| *x > 0.0), "{xs:?}");
                } else {
                    assert!(xs.iter().any(|x| *x <= 0.0), "{xs:?}");
                }
            }
        }
    }
}
