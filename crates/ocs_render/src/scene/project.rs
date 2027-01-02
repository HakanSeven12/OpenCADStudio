// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::plot_hiding::{Hiding, Sight};
use super::*;

mod sheet_view;
mod sheet_fills;

/// The sagitta a plotted curve may keep, as a fraction of its viewport's
/// larger paper side: about 0.006 mm on a 600 mm viewport, below what a
/// 1200 DPI printer resolves.
pub(super) const PLOT_SAGITTA_OF_VIEWPORT: f64 = 1e-5;

/// Share of a body's colour its edges keep when a shaded viewport plots them.
const PLOT_EDGE_SHADE: f32 = 0.3;

/// Half the side of the page the Model tab plots on, in drawing units: more than any
/// drawing takes, as the plot cuts what falls out of its window.
const TAB_PAGE_REACH: f64 = 1e12;

/// The view of the Model tab as a viewport with the point it looks at in the middle.
fn viewport_of_the_tab(camera: &view::camera::Camera) -> document::entities::Viewport {
    let mut viewport = document::entities::Viewport::new();
    viewport.common.handle = Handle::NULL;
    viewport.center = document::types::Vector3::ZERO;
    (viewport.width, viewport.height) = (2.0 * TAB_PAGE_REACH, 2.0 * TAB_PAGE_REACH);
    // A viewport stores how far its eye is as a lens.
    viewport.status.perspective =
        matches!(camera.projection, view::camera::Projection::Perspective);
    viewport.view_height = f64::from(camera.ortho_size() * 2.0).max(1e-9);
    viewport.lens_length = 24.0 * f64::from(camera.distance) / viewport.view_height;
    viewport
}

/// How near the eye a perspective shows anything, as a share of how far the point it
/// looks at is (`Camera::view_proj_rte`).
const NEAREST_IN_SIGHT: f64 = 0.001;

/// How far from the point a viewport looks at a thing may lie to be in sight, towards
/// the eye: the back and the front plane it switches on, and what a perspective
/// whose eye is `eye` away has before the eye.
fn depths_in_sight(vp: &document::entities::Viewport, eye: Option<f64>) -> [f64; 2] {
    let back = match vp.status.back_clipping {
        true => vp.back_clip_z,
        false => f64::NEG_INFINITY,
    };
    // Nothing beside the eye or behind it is in sight.
    let nearest = eye.map_or(f64::INFINITY, |eye| eye * (1.0 - NEAREST_IN_SIGHT));
    let front = match vp.status.front_clipping && vp.status.front_clip_not_at_eye {
        true => nearest.min(vp.front_clip_z),
        false => nearest,
    };
    [back, front]
}

/// How `vp` shows the drawing on its page, `scale` units of it for one of the drawing.
/// The Model tab is its own page (`tab`), whose edges are out of reach.
fn sight_of(
    vp: &document::entities::Viewport,
    camera: &view::camera::Camera,
    scale: f64,
    tab: bool,
) -> Sight {
    let turn = camera.rotation.as_dquat().normalize();
    let perspective = vp.status.perspective && vp.lens_length > 1.0;
    let eye = perspective.then(|| (vp.view_height * vp.lens_length / 24.0).max(0.001));
    Sight {
        target: camera.target,
        middle: glam::DVec2::new(vp.center.x, vp.center.y),
        axes: [glam::DVec3::X, glam::DVec3::Y, glam::DVec3::Z].map(|axis| turn * axis),
        scale,
        eye,
        depths: depths_in_sight(vp, eye),
        reach: (!tab).then(|| vp.width.max(vp.height)),
    }
}

/// A plot fills a 2-D solid only where it faces the viewer, as the screen does.
/// Elsewhere it is its outline, a line like any other (measured).
pub(super) fn hollow_solids_seen_aslant(wires: &mut [WireModel], toward_eye: glam::Vec3) {
    for wire in wires {
        if pipeline::face3d_gpu::planar_solid_faces_view(wire, toward_eye) {
            continue;
        }
        // The fill of a multiline has the lines of its own around it.
        if wire.solid_normal.is_none() {
            wire.fill_tris.clear();
            wire.fill_tris_low.clear();
            continue;
        }
        let corner = |(i, high): (usize, &[f32; 3])| {
            (*high, wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]))
        };
        let corners: Vec<_> = wire.fill_tris.iter().enumerate().map(corner).collect();
        let sides = || {
            let triangles = corners.as_chunks::<3>().0.iter();
            triangles.flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
        };
        // The side two triangles share is inside. Either may name it first.
        let key = |side: [([f32; 3], [f32; 3]); 2]| {
            let mut ends = side.map(|(high, low)| (high.map(f32::to_bits), low.map(f32::to_bits)));
            ends.sort_unstable();
            ends
        };
        let mut times: rustc_hash::FxHashMap<_, usize> = Default::default();
        for side in sides() {
            *times.entry(key(side)).or_default() += 1;
        }
        let (mut points, mut low) = (Vec::new(), Vec::new());
        for side in sides().filter(|[a, b]| a != b) {
            // Each is drawn once.
            if times.insert(key(side), 0).is_some_and(|times| times % 2 == 1) {
                points.extend([side[0].0, side[1].0, [f32::NAN; 3]]);
                low.extend([side[0].1, side[1].1, [0.0; 3]]);
            }
        }
        wire.points = points.into();
        wire.points_low = low.into();
        wire.fill_tris.clear();
        wire.fill_tris_low.clear();
    }
}

/// The model's fills as a plot shows them: pattern and fill wires with their
/// draw depth, hatches, masks and pictures.
pub type PlotFills = (
    Vec<(WireModel, f32)>,
    Vec<HatchModel>,
    Vec<HatchModel>,
    Vec<PlotImage>,
);

impl Scene {
    /// Collect model-space wires projected into paper space for all (or one specific)
    /// user viewports.  `only_vp = Some(h)` restricts output to that viewport.
    /// `plot` adds the edges of 3-D meshes, which the screen draws on the GPU
    /// and the plot must draw as wires; such a set is not cached. `shade` is
    /// the plotted render mode of those meshes (see [`Self::mesh_plot_wires`]).
    pub(super) fn viewport_content_wires(
        &self,
        paper_block: Handle,
        only_vp: Option<Handle>,
        exclude_vp: Option<Handle>,
        plot: bool,
        shade: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<WireModel> {
        use document::entities::Viewport;

        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let viewports: Vec<&Viewport> = viewport_handles
            .iter()
            .filter_map(|handle| match self.session.document.get_entity(*handle) {
                Some(EntityType::Viewport(vp)) => Some(&**vp),
                _ => None,
            })
            .filter(|vp| {
                vp.common.owner_handle == paper_block
                    && vp.is_on()
                    && only_vp.is_none_or(|h| vp.common.handle == h)
                    && (exclude_vp != Some(vp.common.handle))
            })
            .collect();

        self.content_wires(&viewports, None, plot, shade)
    }

    /// The Model tab as `camera` shows it, laid flat for a plot: in drawing units,
    /// from the point the camera looks at, right and up as on the screen.
    pub(super) fn tab_view_wires(
        &self,
        camera: &view::camera::Camera,
        shade: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<WireModel> {
        self.content_wires(&[&viewport_of_the_tab(camera)], Some(camera), true, shade)
    }

    /// The lines of the model as `camera` shows them, through `viewport` or, without
    /// one, on the Model tab.
    fn wires_in_view(
        &self,
        camera: &view::camera::Camera,
        viewport: Option<Handle>,
        plot: bool,
    ) -> Arc<Vec<WireModel>> {
        // A plot has no later frame to catch up on a zoom that just ended,
        // and no pixel to leave a complex linetype's pattern under.
        self.tessellation.complex_lt_plot.set(plot && viewport.is_some());
        // Pass 0.0 for screen height — the CPU-projection / hit-test
        // path wants the full-fidelity (no-LOD-stub) wire list,
        // regardless of paper zoom.
        let wires = match viewport {
            Some(handle) => self.model_wires_for_viewport_arc(handle, 0.0),
            None => self.entity_wires_arc(),
        };
        let wires = self.wires_seen_by(wires, camera, viewport).all();
        self.tessellation.complex_lt_plot.set(false);
        wires
    }

    /// The solids and other bodies of the model in that view.
    fn meshes_in_view(
        &self,
        vp: &document::entities::Viewport,
        camera: &view::camera::Camera,
        viewport: Option<Handle>,
    ) -> Arc<MeshList> {
        let frozen: HashSet<Handle> = vp.frozen_layers.iter().copied().collect();
        let meshes = match viewport {
            Some(handle) => self.meshes_for_viewport(handle, &frozen),
            None => self.meshes_arc(),
        };
        self.with_arch_bodies(meshes, camera, vp.common.handle, &frozen)
    }

    /// The faces that hide what lies behind them in a view that plots in `shade`:
    /// those of `meshes` and the 3D faces among `wires`, but for the objects that do
    /// not plot. As on the screen, a 3D face one sees through hides nothing, and that of
    /// a solid only in Hidden. `None` in the wireframes, and without a
    /// face. The copies that stand for the same block (`stubbable`) have none.
    pub(super) fn hiding_in(
        &self,
        sight: Sight,
        meshes: &[Arc<MeshLodSet>],
        wires: &[WireModel],
        shade: Option<document::entities::ViewportRenderMode>,
    ) -> Option<Hiding> {
        let flags = view::render::render_mode_flags(shade?);
        if !flags.mesh_fill {
            return None;
        }
        let opaque = |alpha: f32| alpha >= super::plot_hiding::OPAQUE;
        let solid = |set: &&Arc<MeshLodSet>| self.mesh_set_plots(set);
        let revealed = !self.session.visibility.revealed.is_empty();
        let face = |wire: &&WireModel| {
            let handle = || Self::handle_from_wire_name(&wire.name);
            wire.fill_is_3d
                && wire.plot_visible
                && opaque(wire.color[3])
                && !(revealed && handle().is_some_and(|handle| self.reveal_only(handle)))
        };
        let (meshes, wires) = (meshes.iter().filter(solid), wires.iter().filter(face));
        Hiding::new(sight, meshes, flags.hidden_line, wires)
    }

    /// What the Model tab makes of a unit of a linetype pattern in a plot.
    pub(super) fn model_pattern_scale(&self) -> f64 {
        view::render::model_linetype_ratio(&self.session.document).map_or(1.0, f64::from)
    }

    /// Takes what the faces hide in a plan of the Model tab out of what goes with its
    /// lines (`plot_wire_groups`). Hidden draws no solid and no gradient fills.
    pub fn hide_in_plan(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        hatches: &mut Vec<HatchModel>,
        masks: &mut Vec<HatchModel>,
        images: &mut Vec<PlotImage>,
    ) {
        let mode = render_mode_override.unwrap_or_else(|| self.active_model_tile_render_mode());
        if view::render::render_mode_flags(mode).hidden_line {
            hatches.retain(|hatch| matches!(hatch.pattern, model::hatch_model::HatchPattern::Pattern(_)));
        }
        if !view::render::render_mode_flags(mode).mesh_fill {
            return;
        }
        let wires = self.entity_wires_arc().all();
        let sight = Sight::along([0.0, 0.0, 1.0]);
        let Some(hiding) = self.hiding_in(sight, &self.meshes_arc(), &wires, Some(mode)) else {
            return;
        };
        hatches.retain_mut(|hatch| hiding.cut_plan_fill(hatch));
        masks.retain_mut(|mask| hiding.cut_plan_fill(mask));
        images.retain_mut(|image| hiding.cut_image(&mut image.image));
    }

    /// Model-space fills projected into every active paper viewport for vector
    /// plotting. The screen renderer projects these on the GPU; PDF generation
    /// needs the equivalent paper-space geometry explicitly.
    pub fn viewport_plot_fills(
        &self,
    ) -> PlotFills {
        self.viewport_plot_fills_skipping(None, &[])
    }

    /// [`Self::viewport_plot_fills`] without the viewports in `skip`, which a
    /// plot draws as rasters. The others plot in `render_mode_override`, or each in
    /// its own mode.
    pub fn viewport_plot_fills_skipping(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        skip: &[Handle],
    ) -> PlotFills {
        use document::entities::Viewport;

        if self.session.current_layout == "Model" {
            return (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let viewports: Vec<&Viewport> = viewport_handles
            .iter()
            .filter_map(|handle| match self.session.document.get_entity(*handle) {
                Some(EntityType::Viewport(viewport))
                    if viewport.common.owner_handle == paper_block
                        && viewport.is_on()
                        && !skip.contains(handle) =>
                {
                    Some(&**viewport)
                }
                _ => None,
            })
            .collect();
        self.content_fills(&viewports, None, render_mode_override)
    }

    /// The fills, masks and pictures that go with [`Self::tab_view_wires`].
    pub fn tab_view_fills(
        &self,
        camera: &view::camera::Camera,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> PlotFills {
        let mode = render_mode_override.unwrap_or_else(|| self.active_model_tile_render_mode());
        self.content_fills(&[&viewport_of_the_tab(camera)], Some(camera), Some(mode))
    }

    /// A content viewport's clip boundary, projected into that viewport's
    /// render-target normalized device coords. Every content viewport goes
    /// through the same stencil path: a rectangular viewport contributes its
    /// own four corners (a full-target mask, since the render rectangle already
    /// clips the edges), a viewport with a `clip_boundary_handle` contributes
    /// that entity's tessellated outline. Returns empty only when the viewport
    /// is degenerate.
    ///
    /// `uo/vo/us/vs` are the visible-sub-rect crop the content camera applies
    /// (see `crop_view_proj`); the same crop is applied here so the boundary
    /// lines up with the content even when the viewport hangs off-canvas.
    pub(super) fn viewport_clip_boundary_ndc(
        &self,
        vp_handle: Handle,
        uo: f32,
        vo: f32,
        us: f32,
        vs: f32,
    ) -> Vec<[f32; 2]> {
        use document::entities::Viewport;
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(vp_handle) else {
            return vec![];
        };
        let vp: &Viewport = vp;
        let pcx = vp.center.x as f32;
        let pcy = vp.center.y as f32;
        let z = vp.center.z as f32;
        let hw = (vp.width / 2.0) as f32;
        let hh = (vp.height / 2.0) as f32;
        if hw.abs() < 1e-6 || hh.abs() < 1e-6 {
            return vec![];
        }
        let poly = if !crate::entities::viewport::is_clipped(vp) {
            // Rectangular viewport → its own four corners (paper coords). These
            // map to full-rect NDC [-1, 1], a no-op mask over a render target
            // that already clips to the rectangle, but it keeps rect and
            // non-rect viewports on one uniform stencil path.
            vec![
                [pcx - hw, pcy - hh, z],
                [pcx + hw, pcy - hh, z],
                [pcx + hw, pcy + hh, z],
                [pcx - hw, pcy + hh, z],
            ]
        } else {
            self.clip_boundary_polygon(vp.clip_boundary_handle, z)
        };
        if poly.len() < 3 {
            return vec![];
        }
        // Paper point → full-rectangle NDC ([-1, 1] across the viewport rect,
        // Y up, matching the content camera + `viewport_screen_rect`), then the
        // same crop the content camera uses to map its visible sub-rect back to
        // NDC [-1, 1].
        let us = us.max(1e-6);
        let vs = vs.max(1e-6);
        let sx = 1.0 / us;
        let sy = 1.0 / vs;
        let tx = (1.0 - 2.0 * uo - us) / us;
        let ty = -(1.0 - 2.0 * vo - vs) / vs;
        poly.iter()
            .map(|p| {
                let nx = (p[0] - pcx) / hw;
                let ny = (p[1] - pcy) / hh;
                [sx * nx + tx, sy * ny + ty]
            })
            .collect()
    }

    /// Tessellated outline of a non-rectangular viewport / XCLIP clip-boundary
    /// entity, in paper coordinates. Closed polylines are sampled directly
    /// because their normal tessellation is a `Contour`, not `Lines`.
    pub fn clip_boundary_polygon(&self, handle: Handle, z: f32) -> Vec<[f32; 3]> {
        clip_boundary_polygon_for_document(&self.session.document, handle, z)
    }

    /// Plot wires for 3-D solids, surfaces and regions, which draw on screen as
    /// GPU meshes and so are absent from the wire set: their feature edges
    /// (triangle edges when a mesh has none) plus the silhouettes seen along
    /// `view`, in absolute WCS, coloured and weighted like their entity.
    pub fn mesh_plot_wires(
        &self,
        meshes: &[Arc<MeshLodSet>],
        view: [f64; 3],
        viewport: Option<Handle>,
        shade: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<WireModel> {
        let sight = Sight::along(view);
        let hiding = self.hiding_in(sight, meshes, &[], shade);
        self.mesh_wires_behind(meshes, &mut [], sight, viewport, shade, hiding.as_ref())
    }

    /// [`Self::mesh_plot_wires`] without what `hiding` hides of them, which are the
    /// faces of the view they are part of in the modes that fill faces. A shaded one
    /// fills them, and the 3D faces of `wires` among them.
    pub(super) fn mesh_wires_behind(
        &self,
        meshes: &[Arc<MeshLodSet>],
        wires: &mut [WireModel],
        sight: Sight,
        viewport: Option<Handle>,
        shade: Option<document::entities::ViewportRenderMode>,
        hiding: Option<&Hiding>,
    ) -> Vec<WireModel> {
        let flags = shade.map(view::render::render_mode_flags);
        // Shaded modes also fill the faces, and drop the edges unless the mode
        // shows them.
        let shaded = flags.is_some_and(|f| f.mesh_fill && !f.hidden_line);
        let edges = !shaded || flags.is_some_and(|f| f.show_3d_edges);
        let mut drawn = match shaded {
            true => self.shaded_faces(sight, meshes, wires),
            false => Vec::new(),
        };
        if !edges {
            return drawn;
        }
        let view = sight.axes[2].to_array();
        for set in meshes {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            let mut points: Vec<[f64; 3]> = Vec::new();
            let painted = flags.is_some_and(|flags| flags.mesh_fill);
            mesh_set_edges(set, view, EdgelessMesh::Triangles, painted, |a, b, through| match hiding {
                Some(hiding) => hiding.edge_parts(a, b, through, &mut points),
                None => points.extend([a, b, [f64::NAN; 3]]),
            });
            if points.is_empty() {
                continue;
            }
            // Of the object: with a material, that of the faces is another.
            let body = set.edge_color.or_else(|| set.display_color()).unwrap_or([0.0, 0.0, 0.0, 1.0]);
            // Over shaded faces an edge in the body's own colour vanishes (a white insulator on
            // white paper): draw it in a dark shade of that colour, as the screen does.
            let color = if shaded {
                let [r, g, b, a] = body;
                [r * PLOT_EDGE_SHADE, g * PLOT_EDGE_SHADE, b * PLOT_EDGE_SHADE, a]
            } else {
                body
            };
            let mut wire = WireModel::solid_f64(handle.value().to_string(), points, color, false);
            wire.set_effective_layer(set.effective_layer.clone());
            if let Some(entity) = self.session.document.get_entity(handle) {
                // `handle` is the reference for a solid in a block, whose own
                // weight is the one that counts.
                wire.line_weight_px = set.edge_weight_px.unwrap_or_else(|| {
                    view::render::render_style_for_viewport(&self.session.document, entity, viewport).3
                });
            }
            wire.plot_visible = self.mesh_set_plots(set);
            drawn.push(wire);
        }
        drawn
    }
}

/// How far a flat triangle strays from the smooth surface its vertex
/// `normals` describe: the sagitta over the side that turns the most. The length of a
/// pipe does not count, only what lies across it.
pub(super) fn facet_sagitta(corners: [[f64; 3]; 3], normals: [[f32; 3]; 3]) -> f64 {
    [[0, 1], [1, 2], [2, 0]]
        .into_iter()
        .map(|[a, b]| {
            let side = glam::DVec3::from(corners[b]) - glam::DVec3::from(corners[a]);
            let unit = |i: usize| glam::Vec3::from(normals[i]).as_dvec3().normalize_or_zero();
            let turn = unit(b) - unit(a);
            // Normals that agree to single precision are those of a flat face.
            if turn.length() > 1e-5 { side.dot(turn).abs() / 8.0 } else { 0.0 }
        })
        .fold(0.0, f64::max)
}

/// What a plot draws of a mesh that carries no edges of its own.
#[derive(Debug, Clone, Copy)]
pub(super) enum EdgelessMesh {
    /// Every triangle edge, as the screen shows the mesh.
    Triangles,
    /// Its creases, open borders and outline seen from `eye` (the camera's
    /// eye of a perspective view) or along the view direction.
    Features { eye: Option<[f64; 3]> },
}

/// Angle between two faces past which their shared edge is a crease.
const FEATURE_CREASE_DEG: f64 = 30.0;

/// The edges a plot draws for one mesh set, in absolute WCS, as `a, b, NaN`
/// triples: its feature edges (for a mesh with none, as `edgeless` says) and
/// the silhouettes of its curved faces seen along `view`. A view that has its
/// faces `painted` also shows where a clipped block cuts them.
pub(super) fn mesh_set_edge_points(
    set: &MeshLodSet,
    view: [f64; 3],
    edgeless: EdgelessMesh,
    painted: bool,
) -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    mesh_set_edges(set, view, edgeless, painted, |a, b, _| points.extend([a, b, [f64::NAN; 3]]));
    points
}

/// Gives `emit` each edge of [`mesh_set_edge_points`], a silhouette with the
/// smooth face it runs through.
pub(super) fn mesh_set_edges(
    set: &MeshLodSet,
    view: [f64; 3],
    edgeless: EdgelessMesh,
    painted: bool,
    mut emit: impl FnMut([f64; 3], [f64; 3], Option<[[f64; 3]; 3]>),
) {
    use document::types::Vector3;
    let place = |p: [f64; 3]| -> [f64; 3] {
        set.instance_transform.map_or(p, |xform| {
            let q = xform.apply(Vector3::new(p[0], p[1], p[2]));
            [q.x, q.y, q.z]
        })
    };
    let ds = |high: [f32; 3], low: Option<&[f32; 3]>| -> [f64; 3] {
        let low = low.copied().unwrap_or([0.0; 3]);
        std::array::from_fn(|i| high[i] as f64 + low[i] as f64)
    };
    let mut segment = |a: [f64; 3], b: [f64; 3]| emit(place(a), place(b), None);
    let (edges, edges_low) = set.geometry_edges();
    if let Some(cut) = set.cut().filter(|_| painted) {
        for (i, pair) in cut.border.as_chunks::<2>().0.iter().enumerate() {
            let end = |k: usize| ds(pair[k], cut.border_low.get(2 * i + k));
            segment(end(0), end(1));
        }
    }
    if set.has_edges() {
        for (i, pair) in edges.as_chunks::<2>().0.iter().enumerate() {
            let a = ds(pair[0], edges_low.get(2 * i));
            let b = ds(pair[1], edges_low.get(2 * i + 1));
            segment(a, b);
        }
    } else if let Some(mesh) = set.geometry_lods().first() {
        let vertex = |i: u32| {
            let i = i as usize;
            ds(mesh.verts[i], mesh.verts_low.get(i))
        };
        match edgeless {
            EdgelessMesh::Triangles => {
                for tri in mesh.indices.as_chunks::<3>().0 {
                    for k in 0..3 {
                        segment(vertex(tri[k]), vertex(tri[(k + 1) % 3]));
                    }
                }
            }
            EdgelessMesh::Features { eye } => {
                let placed: Vec<[f64; 3]> =
                    (0..mesh.verts.len() as u32).map(|i| place(vertex(i))).collect();
                let turn = |n: [f32; 3]| -> [f64; 3] {
                    let n = Vector3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2]));
                    let n = set.instance_transform.map_or(n, |xform| xform.apply_rotation(n));
                    [n.x, n.y, n.z]
                };
                let normals: Vec<[f64; 3]> = if mesh.normals.len() == mesh.verts.len() {
                    mesh.normals.iter().map(|n| turn(*n)).collect()
                } else {
                    Vec::new()
                };
                for [a, b] in mesh_feature_edges(&placed, &normals, &mesh.indices, view, eye) {
                    emit(placed[a], placed[b], None);
                }
            }
        }
    }
    // Silhouettes of curved faces depend on the view, so they are not
    // in the edge list: a cylinder seen side-on needs its two outlines.
    let generators = set
        .instance_source
        .as_ref()
        .map_or(set.curved_gens.as_slice(), |source| {
            source.curved_gens.as_slice()
        });
    // A mesh without edges takes its outline from its own faces (above):
    // the contour through its smooth triangles would add the stubs where it
    // turns behind a thin rim.
    let own_outline = !set.has_edges()
        && !set.geometry_lods().is_empty()
        && matches!(edgeless, EdgelessMesh::Features { .. });
    for generator in generators.iter().filter(|_| !own_outline) {
        // A block instance's source is block-local: place it first, so
        // the contour is taken against the world view direction.
        let placed = set.instance_transform.and_then(|xform| {
            let origin = xform.apply(Vector3::ZERO);
            let axes = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z]
                .map(|axis| xform.apply_rotation(axis))
                .map(|v| [v.x, v.y, v.z]);
            generator.source.transformed(axes, [origin.x, origin.y, origin.z])
        });
        if set.instance_transform.is_some() && placed.is_none() {
            continue;
        }
        let source = placed.as_ref().unwrap_or(&generator.source);
        for ([a, b], through) in source.outline_pieces(view) {
            emit(a, b, through);
        }
    }
}

/// Share of a mesh's size within which two of its vertices are one.
const FEATURE_WELD: f64 = 1e-6;
/// Angle between the vertex normals two faces give a shared vertex past
/// which their edge is a crease: a tessellator repeats a vertex with the
/// normal of each surface where surfaces meet at an angle, and gives one
/// normal where a surface runs on smoothly.
const FEATURE_NORMAL_TURN_DEG: f64 = 15.0;
/// Angle between two faces past which their edge is a crease in a mesh
/// whose vertex normals turn nowhere: one that averages them across its
/// sharp rims too.
const FEATURE_FOLD_DEG: f64 = 40.0;
/// Normals of two faces this close to opposite are taken for one surface
/// whose faces were wound apart (a fold this sharp is no solid's edge).
const FEATURE_FLIPPED_DOT: f64 = -0.94;

/// One face along an edge: its own normal and the vertex normals it gives
/// the edge's two ends.
#[derive(Debug, Clone, Copy)]
struct EdgeSide {
    face: glam::DVec3,
    ends: [glam::DVec3; 2],
}

/// The edges that draw the shape of a triangle mesh without edges of its own:
/// its creases, those between a face turned towards the viewer and one
/// turned away (its outline), the viewer being at `eye` or, without one,
/// along `view`, and its open borders.
///
/// A crease is where the vertex `normals` turn from one face to the next by
/// more than [`FEATURE_NORMAL_TURN_DEG`]: where the surfaces of a solid meet
/// at an angle, not where a coarse or thin triangle tilts on a smooth one.
/// In a mesh whose vertex normals turn nowhere (averaged across its rims),
/// faces meeting at more than [`FEATURE_FOLD_DEG`] make one, and without
/// vertex normals, faces meeting at more than [`FEATURE_CREASE_DEG`]. An
/// outline needs the vertex normals around it to turn from the eye as well
/// as its faces.
///
/// A mesh tessellated face by face repeats its vertices along the seams
/// between its faces, not always to the bit, and two faces may split a seam
/// at different points. Vertices within [`FEATURE_WELD`] of the mesh's size
/// are one, and a border edge that runs along the border of another face is
/// a seam, judged like any edge between two faces.
/// Returns pairs of indices into `placed`.
pub(super) fn mesh_feature_edges(
    placed: &[[f64; 3]],
    normals: &[[f64; 3]],
    indices: &[u32],
    view: [f64; 3],
    eye: Option<[f64; 3]>,
) -> Vec<[usize; 2]> {
    use glam::DVec3;
    let at = |i: usize| DVec3::from_array(placed[i]);
    let (lo, hi) = placed.iter().fold(
        (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(DVec3::from_array(*p)), hi.max(DVec3::from_array(*p))),
    );
    let size = if lo.x <= hi.x { (hi - lo).length() } else { 0.0 };
    let tol = (size * FEATURE_WELD).max(1e-12);
    // Weld: each vertex to the first one within `tol`, found through a grid
    // of `tol` cells and their neighbours.
    let cell = |p: DVec3| (p / tol).floor().as_i64vec3();
    let mut grid: rustc_hash::FxHashMap<glam::I64Vec3, Vec<usize>> =
        rustc_hash::FxHashMap::default();
    let ids: Vec<usize> = (0..placed.len())
        .map(|i| {
            let p = at(i);
            let c = cell(p);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(reps) = grid.get(&(c + glam::I64Vec3::new(dx, dy, dz))) {
                            if let Some(&rep) = reps.iter().find(|&&r| at(r).distance(p) <= tol) {
                                return rep;
                            }
                        }
                    }
                }
            }
            grid.entry(c).or_default().push(i);
            i
        })
        .collect();
    let smooth = normals.len() == placed.len();
    let view = DVec3::from_array(view);
    let toward = |p: DVec3| eye.map_or(view, |eye| DVec3::from_array(eye) - p);
    // Which ways from the eye the vertex normals of the faces around each
    // vertex point: bit 1 towards it, bit 2 away.
    let mut facing = vec![0u8; placed.len()];
    // Each edge's first two faces and how many faces share it.
    let mut edges: rustc_hash::FxHashMap<(usize, usize), ([EdgeSide; 2], u32)> =
        rustc_hash::FxHashMap::default();
    for tri in indices.as_chunks::<3>().0 {
        let corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if corners.iter().any(|&i| i >= placed.len()) {
            continue;
        }
        let v = corners.map(|i| ids[i]);
        let face = (at(v[1]) - at(v[0])).cross(at(v[2]) - at(v[0]));
        let Some(face) = face.try_normalize() else {
            continue;
        };
        let normal = |k: usize| {
            smooth
                .then(|| DVec3::from_array(normals[corners[k]]).try_normalize())
                .flatten()
                .unwrap_or(face)
        };
        let ways = (0..3).fold(0u8, |ways, k| {
            let d = normal(k).dot(toward(at(v[k])));
            ways | if d > 0.0 { 1 } else if d < 0.0 { 2 } else { 3 }
        });
        for &i in &v {
            facing[i] |= ways;
        }
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if a == b {
                continue;
            }
            let (na, nb) = (normal(k), normal((k + 1) % 3));
            let side = EdgeSide {
                face,
                ends: if a < b { [na, nb] } else { [nb, na] },
            };
            let entry = edges.entry((a.min(b), a.max(b))).or_insert(([side; 2], 0));
            if entry.1 < 2 {
                entry.0[entry.1 as usize] = side;
            }
            entry.1 += 1;
        }
    }
    let crease = FEATURE_CREASE_DEG.to_radians().cos();
    let turn = FEATURE_NORMAL_TURN_DEG.to_radians().cos();
    let folded = FEATURE_FOLD_DEG.to_radians().cos();
    // Whether the vertex normals two faces give their edge's ends turn.
    // Orientation-free: two seams' ends may pair up either way.
    let normals_turn = |s0: EdgeSide, s1: EdgeSide| {
        let ends = |x: [DVec3; 2], y: [DVec3; 2]| x[0].dot(y[0]).min(x[1].dot(y[1]));
        ends(s0.ends, s1.ends).max(ends(s0.ends, [s1.ends[1], s1.ends[0]])) < turn
    };
    let trusted = smooth
        && edges
            .values()
            .any(|&([s0, s1], count)| count == 2 && normals_turn(s0, s1));
    // Whether the edge `ia`–`ib` between faces `s0` and `s1` draws; `more`
    // are the ends of the other side's edge, at a seam.
    let feature = |ia: usize, ib: usize, more: [usize; 2], s0: EdgeSide, s1: EdgeSide| {
        let f1 = if s0.face.dot(s1.face) < FEATURE_FLIPPED_DOT { -s1.face } else { s1.face };
        let fold = s0.face.dot(f1);
        let creased = if trusted {
            normals_turn(s0, s1)
        } else if smooth {
            fold < folded
        } else {
            fold < crease
        };
        if creased {
            return true;
        }
        let toward = toward((at(ia) + at(ib)) * 0.5);
        if s0.face.dot(toward) * f1.dot(toward) > 0.0 {
            return false;
        }
        // The faces turn from the eye here; the surface must too, near by:
        // the vertex normals around the edge's ends face both ways. A flat
        // or gently bent face seen edge-on has faces that flip on rounding
        // and tilt alone, and no outline across it.
        !smooth || facing[ia] | facing[ib] | facing[more[0]] | facing[more[1]] == 3
    };
    let mut out = Vec::new();
    let mut borders: Vec<(usize, usize, EdgeSide)> = Vec::new();
    for ((a, b), ([s0, s1], count)) in edges {
        match count {
            1 => borders.push((a, b, s0)),
            2 if !feature(a, b, [a, b], s0, s1) => {}
            _ => out.push([a, b]),
        }
    }
    out.extend(border_features(&borders, &at, tol, &feature));
    out.sort_unstable();
    out
}

/// The border edges of [`mesh_feature_edges`] that draw: those along no
/// other border (the mesh's open borders), and seams whose two sides meet
/// as an edge that draws. A border's partner is another border lying along
/// it, both ways within a quarter of the shorter's length (the sagitta of
/// two chords of one curve), and overlapping it.
fn border_features(
    borders: &[(usize, usize, EdgeSide)],
    at: &dyn Fn(usize) -> glam::DVec3,
    tol: f64,
    feature: &dyn Fn(usize, usize, [usize; 2], EdgeSide, EdgeSide) -> bool,
) -> Vec<[usize; 2]> {
    use glam::DVec3;
    if borders.is_empty() {
        return Vec::new();
    }
    let lengths: Vec<f64> = borders.iter().map(|&(a, b, _)| at(a).distance(at(b))).collect();
    let step = {
        let mut sorted = lengths.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() / 2].max(tol)
    };
    let cell = |p: DVec3| (p / step).floor().as_i64vec3();
    let mut grid: rustc_hash::FxHashMap<glam::I64Vec3, Vec<usize>> =
        rustc_hash::FxHashMap::default();
    for (i, &(a, b, _)) in borders.iter().enumerate() {
        // Every cell the edge passes, at half-cell steps (at most 64).
        let n = ((lengths[i] / step * 2.0).ceil() as usize).clamp(1, 64);
        let mut last = None;
        for k in 0..=n {
            let c = cell(at(a).lerp(at(b), k as f64 / n as f64));
            if last != Some(c) {
                let list = grid.entry(c).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
                last = Some(c);
            }
        }
    }
    let mut out = Vec::new();
    for (i, &(a, b, n0)) in borders.iter().enumerate() {
        let (pa, pb) = (at(a), at(b));
        let len = lengths[i];
        let dir = (pb - pa) / len.max(1e-300);
        // Overlap of border `j` with this one and its partners' verdicts.
        let mut partnered = false;
        let mut draws = false;
        let n = ((len / step * 2.0).ceil() as usize).clamp(1, 64);
        let mut seen: Vec<usize> = Vec::new();
        for k in 0..=n {
            let c = cell(pa.lerp(pb, k as f64 / n as f64));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(list) = grid.get(&(c + glam::I64Vec3::new(dx, dy, dz))) else {
                            continue;
                        };
                        for &j in list {
                            if j == i || seen.contains(&j) {
                                continue;
                            }
                            seen.push(j);
                            let (qa, qb, n1) = (at(borders[j].0), at(borders[j].1), borders[j].2);
                            let reach = (0.25 * len.min(lengths[j])).max(tol);
                            let off = |p: DVec3| (p - pa).reject_from_normalized(dir).length();
                            if off(qa) > reach || off(qb) > reach {
                                continue;
                            }
                            let (s, t) = ((qa - pa).dot(dir), (qb - pa).dot(dir));
                            let overlap = s.max(t).min(len) - s.min(t).max(0.0);
                            if overlap <= tol.max(1e-3 * len) {
                                continue;
                            }
                            partnered = true;
                            draws |= feature(a, b, [borders[j].0, borders[j].1], n0, n1);
                        }
                    }
                }
            }
        }
        if !partnered || draws {
            out.push([a, b]);
        }
    }
    out
}

pub fn clip_boundary_polygon_for_document(
    document: &Document,
    handle: Handle,
    z: f32,
) -> Vec<[f32; 3]> {
    use std::f64::consts::TAU;
    let Some(entity) = document.get_entity(handle) else {
        return vec![];
    };
    // Circles and ellipses tessellate directly — their `to_render` returns a
    // parametric RenderObject (not `Lines`), so extracting a polygon there
    // would come back empty. Everything else (splines, polylines, …) reuses
    // the entity's own `Lines` tessellation.
    const N: usize = 64;
    match entity {
        EntityType::Circle(c) => (0..N)
            .map(|i| {
                let a = i as f64 * TAU / N as f64;
                [
                    (c.center.x + a.cos() * c.radius) as f32,
                    (c.center.y + a.sin() * c.radius) as f32,
                    z,
                ]
            })
            .collect(),
        EntityType::Ellipse(el) => {
            // major_axis = center → major endpoint; minor = perp(major) × ratio.
            let (mx, my) = (el.major_axis.x, el.major_axis.y);
            let r = el.minor_axis_ratio;
            (0..N)
                .map(|i| {
                    let t = i as f64 * TAU / N as f64;
                    let px = mx * t.cos() - my * r * t.sin();
                    let py = my * t.cos() + mx * r * t.sin();
                    [(el.center.x + px) as f32, (el.center.y + py) as f32, z]
                })
                .collect()
        }
        EntityType::LwPolyline(polyline) if polyline.is_closed => {
            let vertices: Vec<([f64; 2], f64)> = polyline
                .vertices
                .iter()
                .map(|vertex| ([vertex.location.x, vertex.location.y], vertex.bulge))
                .collect();
            sample_polyline_clip_boundary(
                &vertices,
                polyline.elevation,
                (polyline.normal.x, polyline.normal.y, polyline.normal.z),
                z,
            )
        }
        EntityType::Polyline2D(polyline) if polyline.is_closed() => {
            let vertices: Vec<([f64; 2], f64)> = polyline
                .vertices
                .iter()
                .map(|vertex| ([vertex.location.x, vertex.location.y], vertex.bulge))
                .collect();
            sample_polyline_clip_boundary(
                &vertices,
                polyline.elevation,
                (polyline.normal.x, polyline.normal.y, polyline.normal.z),
                z,
            )
        }
        EntityType::Polyline(polyline) if polyline.is_closed() => polyline
            .vertices
            .iter()
            .map(|vertex| [vertex.location.x as f32, vertex.location.y as f32, z])
            .collect(),
        EntityType::Polyline3D(polyline) if polyline.flags.closed => polyline
            .vertices
            .iter()
            .map(|vertex| [vertex.position.x as f32, vertex.position.y as f32, z])
            .collect(),
        // Anything else that draws as a plane curve — a circle, an ellipse, a
        // bulged polyline, a spline — is sampled through its own geometry,
        // which is where every entity's curve is defined once.
        _ => crate::entities::curve::entity_curve(entity)
            .map(|planar| crate::entities::curve::curve_points(&planar))
            .unwrap_or_default()
            .into_iter()
            .filter(|point| point[0].is_finite() && point[1].is_finite())
            .map(|point| [point[0] as f32, point[1] as f32, z])
            .collect(),
    }
}

fn sample_polyline_clip_boundary(
    vertices: &[([f64; 2], f64)],
    elevation: f64,
    normal: (f64, f64, f64),
    z: f32,
) -> Vec<[f32; 3]> {
    if vertices.len() < 3 {
        return Vec::new();
    }
    let to_wcs = |point: [f64; 2]| {
        crate::entities::transform::ocs_point_to_wcs((point[0], point[1], elevation), normal)
    };
    let mut output = Vec::new();
    let first = to_wcs(vertices[0].0);
    output.push([first.0 as f32, first.1 as f32, z]);
    for index in 0..vertices.len() {
        let (start, bulge) = vertices[index];
        let end_index = (index + 1) % vertices.len();
        let end = vertices[end_index].0;
        if let Some(arc) = crate::entities::common::BulgeArc::from_bulge(start, end, bulge) {
            let steps =
                ((arc.sweep.abs() / std::f64::consts::TAU * 64.0).ceil() as usize).clamp(4, 64);
            for step in 1..=steps {
                if end_index == 0 && step == steps {
                    break;
                }
                let point = to_wcs(arc.sample(step as f64 / steps as f64));
                output.push([point.0 as f32, point.1 as f32, z]);
            }
        } else if end_index != 0 {
            let point = to_wcs(end);
            output.push([point.0 as f32, point.1 as f32, z]);
        }
    }
    output
}

/// The outline of what a page shows; the Model tab has none.
fn page_outline(outline: &[[f64; 2]], tab: bool) -> Option<Vec<[f64; 2]>> {
    if tab {
        return None;
    }
    let mut outline = outline.to_vec();
    if ocs_geom::geom2d::signed_area(&outline) < 0.0 {
        outline.reverse();
    }
    Some(outline)
}

/// What a viewport shows of the sheet: its rectangle, and its outline when that
/// is another shape.
struct SheetClip<'a> {
    /// xmin, ymin, xmax, ymax.
    rect: [f32; 4],
    outline: Option<&'a [[f32; 2]]>,
}

impl SheetClip<'_> {
    /// The parts of a ring that show, without the pieces of the sheet in `before`,
    /// which other things take.
    fn rings(&self, ring: &[[f32; 2]], before: &[Vec<[f64; 2]>]) -> Vec<Vec<[f32; 2]>> {
        let [xmin, ymin, xmax, ymax] = self.rect;
        let ring = clip_polygon_to_rect(ring, xmin, ymin, xmax, ymax);
        if ring.len() < 3 {
            return Vec::new();
        }
        let rings = match self.outline {
            Some(outline) => ocs_geom::geom2d::intersect_rings_even_odd_f32(&[&ring], outline),
            None => vec![ring],
        };
        if before.is_empty() {
            return rings;
        }
        let rings = rings.iter().map(|ring| ring.iter().map(|at| at.map(f64::from)).collect());
        let left = ocs_geom::geom2d::area_without(&rings.collect::<Vec<_>>(), before);
        left.iter().map(|ring| ring.iter().map(|at| at.map(|v| v as f32)).collect()).collect()
    }
}

/// `in_sight` leaves of a ring what is before the eye. `before` are the pieces of the
/// sheet that the faces before the fill take.
fn project_plot_fill<F, G>(
    mut fill: HatchModel,
    project: &F,
    in_sight: &G,
    clip: &SheetClip,
    before: &[Vec<[f64; 2]>],
) -> Option<HatchModel>
where
    F: Fn([f64; 3]) -> Option<[f32; 2]>,
    G: Fn(Vec<[f64; 3]>) -> Vec<[f64; 3]>,
{
    // A gradient runs across the whole fill and turns with the view, whatever
    // part of the fill the viewport shows.
    let gradient = matches!(fill.pattern, model::hatch_model::HatchPattern::Gradient { .. });
    let mut whole: Vec<[f32; 2]> = Vec::new();
    let mut output = Vec::new();
    let mut ring = Vec::new();
    let mut flush_ring = |ring: &mut Vec<[f64; 3]>, output: &mut Vec<[f32; 2]>| {
        let ring = &mut in_sight(std::mem::take(ring)).into_iter().filter_map(project).collect::<Vec<_>>();
        if ring.len() < 3 {
            return;
        }
        if ring.first() == ring.last() {
            ring.pop();
        }
        if gradient {
            whole.extend(ring.iter());
        }
        for mut clipped in clip.rings(ring, before) {
            if clipped.first() != clipped.last() {
                clipped.push(clipped[0]);
            }
            if !output.is_empty() {
                output.push([f32::NAN, f32::NAN]);
            }
            output.extend(clipped);
        }
    };
    let gradient_angle = projected_gradient_angle(&fill, project);
    // The outline a clipped block cut the fill from.
    let uncut = fill.take_gradient_outline();
    if let (Some(plane), Some(boundary)) = (fill.fill_plane, fill.fill_plane_boundary.as_deref()) {
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        for &[x, y] in boundary {
            if x.is_nan() || y.is_nan() {
                flush_ring(&mut ring, &mut output);
                continue;
            }
            ring.push(plane.point_at([x as f64, y as f64]));
        }
    } else {
        for &[x, y] in fill.boundary.iter() {
            if x.is_nan() || y.is_nan() {
                flush_ring(&mut ring, &mut output);
                continue;
            }
            ring.push([fill.world_origin[0] + x as f64, fill.world_origin[1] + y as f64, 0.0]);
        }
    }
    flush_ring(&mut ring, &mut output);
    if output.is_empty() {
        return None;
    }
    fill.world_origin = [0.0, 0.0];
    if let Some(uncut) = uncut {
        whole.clear();
        for ring in uncut.split(|at| !at.iter().all(|v| v.is_finite())) {
            whole.extend(in_sight(ring.to_vec()).into_iter().filter_map(project));
        }
    }
    if gradient {
        fill.boundary = std::sync::Arc::new(whole);
        fill.keep_gradient_box(gradient_angle);
    }
    fill.boundary = std::sync::Arc::new(output);
    fill.boundary_wcs = None;
    fill.fill_plane = None;
    fill.fill_plane_boundary = None;
    Some(fill)
}

/// The angle, in degrees, a gradient fill runs at on the sheet: the direction
/// of its own angle as `project` shows it. `None` for other fills.
fn projected_gradient_angle<F>(fill: &HatchModel, project: &F) -> Option<f32>
where
    F: Fn([f64; 3]) -> Option<[f32; 2]>,
{
    let model::hatch_model::HatchPattern::Gradient { angle_deg, .. } = fill.pattern else {
        return None;
    };
    let frame = fill.gradient_box(angle_deg)?;
    let reach = frame.half_u.max(frame.half_w);
    let ends = [-reach, reach].map(|u| {
        let [x, y] = frame.local(u, 0.0);
        let point = match fill.fill_plane {
            Some(plane) => ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis)
                .point_at([x, y]),
            None => [fill.world_origin[0] + x, fill.world_origin[1] + y, 0.0],
        };
        project(point)
    });
    let [Some(start), Some(end)] = ends else {
        return None;
    };
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    (dx != 0.0 || dy != 0.0).then(|| dy.atan2(dx).to_degrees())
}

fn clip_polygon_to_rect(
    polygon: &[[f32; 2]],
    xmin: f32,
    ymin: f32,
    xmax: f32,
    ymax: f32,
) -> Vec<[f32; 2]> {
    let mut output = polygon.to_vec();
    for (edge, value) in [(0u8, xmin), (1, xmax), (2, ymin), (3, ymax)] {
        let input = std::mem::take(&mut output);
        let Some(&last) = input.last() else {
            break;
        };
        let mut previous = last;
        let mut previous_inside = polygon_edge_inside(previous, edge, value);
        for current in input {
            let current_inside = polygon_edge_inside(current, edge, value);
            if current_inside != previous_inside {
                output.push(polygon_edge_intersection(previous, current, edge, value));
            }
            if current_inside {
                output.push(current);
            }
            previous = current;
            previous_inside = current_inside;
        }
    }
    output
}

fn polygon_edge_inside(point: [f32; 2], edge: u8, value: f32) -> bool {
    match edge {
        0 => point[0] >= value,
        1 => point[0] <= value,
        2 => point[1] >= value,
        _ => point[1] <= value,
    }
}

fn polygon_edge_intersection(start: [f32; 2], end: [f32; 2], edge: u8, value: f32) -> [f32; 2] {
    if edge <= 1 {
        let dx = end[0] - start[0];
        let t = if dx.abs() > 1e-12 {
            (value - start[0]) / dx
        } else {
            0.0
        };
        [value, start[1] + (end[1] - start[1]) * t]
    } else {
        let dy = end[1] - start[1];
        let t = if dy.abs() > 1e-12 {
            (value - start[1]) / dy
        } else {
            0.0
        };
        [start[0] + (end[0] - start[0]) * t, value]
    }
}

// ── Paper boundary wire ────────────────────────────────────────────────────

// ── Cohen-Sutherland line clipping ───────────────────────────────────────

/// Clip a single segment (x0,y0)→(x1,y1) against the axis-aligned rectangle
/// [xmin,xmax]×[ymin,ymax], given as its left, bottom, right and top edge.  Returns the clipped endpoints or `None` if the
/// segment is entirely outside.
fn cs_clip(
    [mut x0, mut y0]: [f32; 2],
    [mut x1, mut y1]: [f32; 2],
    [xmin, ymin, xmax, ymax]: [f32; 4],
) -> Option<(f32, f32, f32, f32)> {
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const BOTTOM: u8 = 4;
    const TOP: u8 = 8;

    let code = |x: f32, y: f32| -> u8 {
        let mut c = 0u8;
        if x < xmin {
            c |= LEFT;
        } else if x > xmax {
            c |= RIGHT;
        }
        if y < ymin {
            c |= BOTTOM;
        } else if y > ymax {
            c |= TOP;
        }
        c
    };

    let mut c0 = code(x0, y0);
    let mut c1 = code(x1, y1);

    loop {
        if c0 | c1 == 0 {
            return Some((x0, y0, x1, y1));
        }
        if c0 & c1 != 0 {
            return None;
        }
        let cout = if c0 != 0 { c0 } else { c1 };
        let (x, y);
        if cout & TOP != 0 {
            x = x0 + (x1 - x0) * (ymax - y0) / (y1 - y0);
            y = ymax;
        } else if cout & BOTTOM != 0 {
            x = x0 + (x1 - x0) * (ymin - y0) / (y1 - y0);
            y = ymin;
        } else if cout & RIGHT != 0 {
            y = y0 + (y1 - y0) * (xmax - x0) / (x1 - x0);
            x = xmax;
        } else {
            y = y0 + (y1 - y0) * (xmin - x0) / (x1 - x0);
            x = xmin;
        }
        if cout == c0 {
            x0 = x;
            y0 = y;
            c0 = code(x0, y0);
        } else {
            x1 = x;
            y1 = y;
            c1 = code(x1, y1);
        }
    }
}

/// Cut a convex polygon (each corner with its depth toward the eye) to the depths
/// `back..=front`.
pub(super) fn clip_polygon_to_depth(
    corners: &[(glam::DVec3, f64)],
    back: f64,
    front: f64,
) -> Vec<glam::DVec3> {
    let mut ring = corners.to_vec();
    for (limit, sense) in [(back, 1.0), (front, -1.0)] {
        if !limit.is_finite() {
            continue;
        }
        let inside = |depth: f64| (depth - limit) * sense;
        let mut kept = Vec::with_capacity(ring.len() + 1);
        for (i, &(a, from)) in ring.iter().enumerate() {
            let (b, to) = ring[(i + 1) % ring.len()];
            let (from, to) = (inside(from), inside(to));
            if from >= 0.0 {
                kept.push(ring[i]);
            }
            if (from < 0.0) != (to < 0.0) {
                kept.push((a.lerp(b, from / (from - to)), limit));
            }
        }
        ring = kept;
    }
    ring.into_iter().map(|(at, _)| at).collect()
}

/// Cut a polyline of the drawing (each point with its depth toward the eye) to
/// the depths `back..=front`, breaking it with NaN where it leaves them.
pub(super) fn clip_polyline_to_depth(pts: &[(glam::DVec3, f64)], back: f64, front: f64) -> Vec<glam::DVec3> {
    const NAN3: glam::DVec3 = glam::DVec3::NAN;
    let lerp = |a: glam::DVec3, b: glam::DVec3, t: f64| a.lerp(b, t);
    let mut out: Vec<glam::DVec3> = Vec::new();
    let mut open = false;
    for pair in pts.windows(2) {
        let ((a, da), (b, db)) = (pair[0], pair[1]);
        if !a.is_finite() || !b.is_finite() {
            if open {
                out.push(NAN3);
                open = false;
            }
            continue;
        }
        // Parametric extent of the segment inside the slab.
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for (limit, below) in [(back, true), (front, false)] {
            if !limit.is_finite() {
                continue;
            }
            let (sa, sb) = if below {
                (da - limit, db - limit)
            } else {
                (limit - da, limit - db)
            };
            if sa < 0.0 && sb < 0.0 {
                t0 = 1.0;
                t1 = 0.0;
            } else if sa < 0.0 {
                t0 = t0.max(sa / (sa - sb));
            } else if sb < 0.0 {
                t1 = t1.min(sa / (sa - sb));
            }
        }
        if t0 > t1 {
            if open {
                out.push(NAN3);
                open = false;
            }
            continue;
        }
        if !open || t0 > 0.0 {
            if open {
                out.push(NAN3);
            }
            out.push(lerp(a, b, t0));
        }
        out.push(lerp(a, b, t1));
        open = t1 >= 1.0;
        if !open {
            out.push(NAN3);
        }
    }
    while out.last().is_some_and(|p| !p[0].is_finite()) {
        out.pop();
    }
    out
}

/// A part of a dashed line.
struct DashPiece {
    points: Vec<[f32; 3]>,
    /// Where each point lies in the pattern of the whole line and, last, the
    /// layout of that pattern: the length of the run, or of a closed path as a
    /// negative number.
    stations: Vec<f32>,
    /// How wide it is at each point, when that varies along the whole line.
    widths: Vec<f32>,
}

/// The parts of a dashed line inside `rect`.
fn clipped_dash_pieces(whole: &WireModel, rect: [f32; 4], z: f32) -> Vec<DashPiece> {
    let dashes = crate::scene::pipeline::wire_gpu::wire_distances(whole);
    let points: Vec<[f32; 3]> = whole.points.iter().copied().collect();
    let up = |p: &[f32; 3]| !p[0].is_finite() || !p[1].is_finite();
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < points.len() {
        let end = points[start..].iter().position(up).map_or(points.len(), |n| start + n);
        if end > start + 1 {
            let clip = |of_points: &[f32]| {
                let own = Some(&of_points[start..end]);
                clip_polyline_to_rect(&points[start..end], own, rect[0], rect[1], rect[2], rect[3], z)
            };
            let (clipped, stations) = clip(&dashes.dists);
            let tapers = whole.taper_widths.len() == points.len();
            let widths = if tapers { clip(&whole.taper_widths).1 } else { Vec::new() };
            let mut at = 0;
            for piece in clipped.split(up) {
                if piece.len() > 1 {
                    let mut stations = stations[at..at + piece.len()].to_vec();
                    stations.push(dashes.run_totals[start]);
                    pieces.push(DashPiece {
                        points: piece.to_vec(),
                        stations,
                        widths: widths.get(at..at + piece.len()).unwrap_or_default().to_vec(),
                    });
                }
                at += piece.len() + 1;
            }
        }
        start = end + 1;
    }
    pieces
}

/// Clip a projected polyline (NaN-separated segments) to the viewport rectangle.
/// Returns a new points vec with proper NaN separators at clip boundaries.
fn clip_polyline_to_rect(
    pts: &[[f32; 3]],
    stations: Option<&[f32]>,
    xmin: f32,
    ymin: f32,
    xmax: f32,
    ymax: f32,
    z: f32,
) -> (Vec<[f32; 3]>, Vec<f32>) {
    const NAN3: [f32; 3] = [f32::NAN, f32::NAN, f32::NAN];
    let mut result: Vec<[f32; 3]> = Vec::new();
    let mut result_stations = Vec::new();
    let mut i = 0;

    while i < pts.len() {
        // Skip NaN separators.
        if pts[i][0].is_nan() || pts[i][1].is_nan() {
            i += 1;
            continue;
        }
        // Gather contiguous run of finite points.
        let start = i;
        while i < pts.len() && pts[i][0].is_finite() && pts[i][1].is_finite() {
            i += 1;
        }
        let seg = &pts[start..i];
        if seg.len() < 2 {
            continue;
        }

        // Clip each edge and track pen state to insert NaN on lift.
        let mut pen_down = false;
        for j in 0..seg.len() - 1 {
            let [x0, y0, _] = seg[j];
            let [x1, y1, _] = seg[j + 1];
            match cs_clip([x0, y0], [x1, y1], [xmin, ymin, xmax, ymax]) {
                None => {
                    pen_down = false;
                }
                Some((cx0, cy0, cx1, cy1)) => {
                    let parameter = |x: f32, y: f32| {
                        let dx = x1 - x0;
                        let dy = y1 - y0;
                        if dx.abs() >= dy.abs() && dx.abs() > 1e-12 {
                            (x - x0) / dx
                        } else if dy.abs() > 1e-12 {
                            (y - y0) / dy
                        } else {
                            0.0
                        }
                    };
                    let station = |t: f32| {
                        stations.map_or(0.0, |values| {
                            let start_station = values[start + j];
                            start_station + (values[start + j + 1] - start_station) * t
                        })
                    };
                    if !pen_down {
                        if !result.is_empty() {
                            result.push(NAN3);
                            if stations.is_some() {
                                result_stations.push(0.0);
                            }
                        }
                        result.push([cx0, cy0, z]);
                        if stations.is_some() {
                            result_stations.push(station(parameter(cx0, cy0)));
                        }
                        pen_down = true;
                    } else if let Some(&[lx, ly, _]) = result.last() {
                        if (lx - cx0).abs() > 1e-4 || (ly - cy0).abs() > 1e-4 {
                            result.push(NAN3);
                            result.push([cx0, cy0, z]);
                            if stations.is_some() {
                                result_stations.push(0.0);
                                result_stations.push(station(parameter(cx0, cy0)));
                            }
                        }
                    }
                    result.push([cx1, cy1, z]);
                    if stations.is_some() {
                        result_stations.push(station(parameter(cx1, cy1)));
                    }
                    // If the exit point was clipped, lift pen.
                    if (cx1 - x1).abs() > 1e-4 || (cy1 - y1).abs() > 1e-4 {
                        pen_down = false;
                    }
                }
            }
        }
    }
    // Remove trailing NaN.
    while result
        .last()
        .map(|p: &[f32; 3]| p[0].is_nan())
        .unwrap_or(false)
    {
        result.pop();
        if stations.is_some() {
            result_stations.pop();
        }
    }
    (result, result_stations)
}

/// Decoded image geometry plus inherited block/viewport clip boundaries.
#[derive(Clone, Debug)]
pub struct PlotImage {
    pub image: ImageModel,
    pub clips: Vec<Vec<[f64; 2]>>,
    /// Fade of a picture or an underlay toward the paper, independent of
    /// entity plot transparency.
    pub raster_fade: u8,
    /// Pixel adjustments of an image with a region decoder, which the
    /// plot applies to the source pixels it reads again.
    pub region_adjustments: Option<ocs_model::media::image_source::RasterAdjust>,
    /// The page of a PDF underlay the picture is a raster of, when it is
    /// shown in its own colours: a PDF takes the page itself.
    pub underlay_page: Option<UnderlayPage>,
}

impl PlotImage {
    /// How strongly the picture covers the paper: its own opacity in a plot
    /// with transparency, its fade alone in one without.
    pub fn plotted_opacity(&self, transparency: bool) -> f32 {
        if transparency {
            self.image.opacity.clamp(0.0, 1.0)
        } else {
            1.0 - f32::from(self.raster_fade.min(100)) / 100.0
        }
    }
}

/// A page of a PDF file that an underlay shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnderlayPage {
    /// The file, or the registered copy of it with the underlay's layers.
    pub source: String,
    /// Counted from 0.
    pub page: usize,
    /// White lets what lies under the page show (the background adjustment).
    pub white_clear: bool,
}
