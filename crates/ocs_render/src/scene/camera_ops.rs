// Camera / view operations on `Scene`: zoom, fit-all, named-view restore,
// camera<->document sync, and per-tile grid/snap. (The actual screen-space
// hit-testing lives in `scene::pick::hit_test`.)
use super::hidden_clouds::HiddenClouds;
use super::point_table::PointTable;
use super::*;

pub(super) fn rendered_wire_bounds(
    wires: &[WireModel],
    fallback_z: f64,
) -> Option<(glam::DVec3, glam::DVec3)> {
    rendered_wire_bounds_memo(wires, fallback_z, &mut StubBounds::new())
}

/// Bounds of each stub prototype already measured, by its allocation: an
/// array of a thousand copies measures its one prototype once.
type StubBounds = std::collections::HashMap<usize, Option<(glam::DVec3, glam::DVec3)>>;

/// Bounds of a block's resident wires, by the entity that drew them
/// ([`Scene::visible_block_bounds`]).
#[derive(Default)]
pub(crate) struct WireExtents {
    /// The geometry epoch the bounds reflect.
    epoch: u64,
    per_handle: HashMap<Handle, (glam::DVec3, glam::DVec3)>,
    /// Base points of infinite lines, which bound nothing themselves.
    infinite: HashMap<Handle, Vec<glam::DVec3>>,
    /// Wires that name no entity (synthesized markers).
    loose: Option<(glam::DVec3, glam::DVec3)>,
    /// The block's plain points and the table they were measured from.
    points: (u64, Option<(glam::DVec3, glam::DVec3)>),
}

impl WireExtents {
    /// Measure the plain points, unless they are the ones measured last.
    fn add_points(&mut self, points: &PointTable) {
        if self.points.0 == points.content_gen() {
            return;
        }
        let mut bounds = None;
        points.for_each_box(|lo, hi| fold_sane_bounds(&mut bounds, Some((lo, hi))));
        self.points = (points.content_gen(), bounds);
    }

    /// Measure `wires`: all drawn by `owner` when given, else each keyed by
    /// the entity its name carries.
    fn add_wires(
        &mut self,
        document: &Document,
        owner: Option<Handle>,
        wires: &[WireModel],
        stub_bounds: &mut StubBounds,
    ) {
        for wire in wires {
            let named = Scene::handle_from_wire_name(&wire.name);
            let entity = named.and_then(|handle| document.get_entity(handle));
            // A block whose content draws no wire (3D solids only) leaves a
            // marker carrying just its insertion snap. The content counts
            // through its meshes; the insertion point is no geometry, and a
            // georeferenced block's sits far from what it draws (#1829).
            // A stub is no such marker: it carries no points of its own but
            // stands for a copy of the block's wires (array items included).
            if is_insertion_marker(entity, wire) {
                continue;
            }
            let key = owner.or(named);
            if entity.is_some_and(|entity| matches!(entity, EntityType::XLine(_) | EntityType::Ray(_))) {
                let points = wire
                    .key_vertices
                    .iter()
                    .map(|&[x, y, z]| glam::DVec3::new(x, y, z))
                    .filter(|point| point.is_finite());
                self.infinite.entry(key.unwrap_or(Handle::NULL)).or_default().extend(points);
                continue;
            }
            let bounds = rendered_wire_bounds_memo(std::slice::from_ref(wire), 0.0, stub_bounds);
            match key {
                Some(handle) => {
                    let mut slot = self.per_handle.get(&handle).copied();
                    fold_sane_bounds(&mut slot, bounds);
                    if let Some(slot) = slot {
                        self.per_handle.insert(handle, slot);
                    }
                }
                None => fold_sane_bounds(&mut self.loose, bounds),
            }
        }
    }

    /// Bounds of everything measured, and the infinite lines' base points.
    /// The `concealed` point clouds are left out.
    fn total(&self, concealed: &HiddenClouds) -> (Option<(glam::DVec3, glam::DVec3)>, Vec<glam::DVec3>) {
        let mut bounds = self.loose;
        fold_sane_bounds(&mut bounds, self.points.1);
        for (handle, &pair) in &self.per_handle {
            if !concealed.contains(handle) {
                fold_sane_bounds(&mut bounds, Some(pair));
            }
        }
        (bounds, self.infinite.values().flatten().copied().collect())
    }
}

/// A block reference's insertion marker: a wire that carries no drawn
/// points, only the insertion snap. It bounds nothing, and a block drawn at
/// survey coordinates is often inserted far from where its content lands.
fn is_insertion_marker(entity: Option<&EntityType>, wire: &WireModel) -> bool {
    matches!(entity, Some(EntityType::Insert(_)))
        && wire.stub().is_none()
        && wire.points.is_empty()
        && wire.text_verts.is_empty()
}

fn rendered_wire_bounds_memo(
    wires: &[WireModel],
    fallback_z: f64,
    stub_bounds: &mut StubBounds,
) -> Option<(glam::DVec3, glam::DVec3)> {
    let mut min = glam::DVec3::splat(f64::INFINITY);
    let mut max = glam::DVec3::splat(f64::NEG_INFINITY);
    macro_rules! include_bound {
        ($p:expr) => {
            let point: glam::DVec3 = $p;
            if point.is_finite() {
                min = min.min(point);
                max = max.max(point);
            }
        };
    }

    for wire in wires {
        // A stub stands for its prototype moved by `delta` (the copies of a
        // block drawn many times, the items of an array): bound the
        // prototype in f64 and move that box, rather than the stub's f32 XY
        // box, which loses a georeferenced drawing's precision and its Z.
        if let Some(stub) = wire.stub() {
            let key = std::sync::Arc::as_ptr(&stub.prototype) as usize;
            let prototype = match stub_bounds.get(&key) {
                Some(bounds) => *bounds,
                None => {
                    let bounds =
                        rendered_wire_bounds_memo(&stub.prototype, fallback_z, stub_bounds);
                    stub_bounds.insert(key, bounds);
                    bounds
                }
            };
            if let Some((lo, hi)) = prototype {
                let delta = glam::DVec3::from_array(stub.delta);
                include_bound!(lo + delta);
                include_bound!(hi + delta);
            }
            continue;
        }
        let mut has_precise_position = false;
        let hw = wire.world_width as f64 * 0.5;

        for (index, &[x, y, z]) in wire.points.iter().enumerate() {
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            let p = glam::DVec3::new(
                x as f64 + low[0] as f64,
                y as f64 + low[1] as f64,
                z as f64 + low[2] as f64,
            );
            if hw > 0.0 {
                include_bound!(p - glam::DVec3::splat(hw));
                include_bound!(p + glam::DVec3::splat(hw));
            } else {
                include_bound!(p);
            }
            has_precise_position = true;
        }
        for vertex in &wire.text_verts {
            include_bound!(glam::DVec3::new(
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
                vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
            ));
            has_precise_position = true;
        }
        // An insertion point is no vertex of what is drawn from it. The cloud
        // of a survey is thousands of kilometres from its own (#4627).
        let anchored = has_precise_position
            && wire.key_vertices.len() == 1
            && wire
                .iter_snap_points()
                .any(|(_, hint)| matches!(hint, crate::display::wire_model::SnapHint::Insertion));
        for &[x, y, z] in wire.key_vertices.iter().filter(|_| !anchored) {
            let p = glam::DVec3::new(x, y, z);
            if hw > 0.0 {
                include_bound!(p - glam::DVec3::splat(hw));
                include_bound!(p + glam::DVec3::splat(hw));
            } else {
                include_bound!(p);
            }
            has_precise_position = true;
        }
        // Snap points are not drawn geometry: an arc's centre or a text's
        // alignment point can sit far outside what the entity draws (#3205).
        // They only stand in for a wire that has no drawn points at all, and
        // then without the centres: a solid's nearly flat elliptical edge has
        // its centre thousands of units away (#5192).
        if !has_precise_position {
            for (point, hint) in wire.iter_snap_points() {
                if matches!(
                    hint,
                    crate::display::wire_model::SnapHint::Center
                        | crate::display::wire_model::SnapHint::ArcCenter
                ) {
                    continue;
                }
                include_bound!(point);
                has_precise_position = true;
            }
        }

        if !has_precise_position {
            let [x0, y0, x1, y1] = wire.aabb;
            if wire.aabb != WireModel::UNBOUNDED_AABB
                && [x0, y0, x1, y1].iter().all(|value| value.is_finite())
                && x0 <= x1
                && y0 <= y1
            {
                include_bound!(glam::DVec3::new(
                    x0 as f64 - hw,
                    y0 as f64 - hw,
                    fallback_z - hw
                ));
                include_bound!(glam::DVec3::new(
                    x1 as f64 + hw,
                    y1 as f64 + hw,
                    fallback_z + hw
                ));
            }
        }
    }

    if min.is_finite() && max.is_finite() {
        Some((min, max))
    } else {
        None
    }
}

/// Merge `pair` into `bounds`, dropping coordinates that are parser junk
/// rather than geometry: DXF writes ±1e20 as its "no extents" sentinel,
/// past 1e16 an f32 has no resolution left to place a point with, and a
/// NaN or infinite corner frames nothing.
pub(super) fn fold_sane_bounds(
    bounds: &mut Option<(glam::DVec3, glam::DVec3)>,
    pair: Option<(glam::DVec3, glam::DVec3)>,
) {
    const SANE_EXTENT: f64 = 1.0e16;
    let Some((lo, hi)) = pair else {
        return;
    };
    if !(lo.is_finite() && hi.is_finite())
        || lo.abs().max_element() >= SANE_EXTENT
        || hi.abs().max_element() >= SANE_EXTENT
    {
        return;
    }
    *bounds = Some(match *bounds {
        Some((min, max)) => (min.min(lo), max.max(hi)),
        None => (lo, hi),
    });
}

fn block_entity_transform(
    document: &Document,
    block_name: &str,
    target: Handle,
    visited: &mut Vec<String>,
    annotation_scale: f32,
) -> Option<document::types::Transform> {
    if visited
        .iter()
        .any(|name| name.eq_ignore_ascii_case(block_name))
    {
        return None;
    }
    let record = document
        .block_records
        .iter()
        .find(|record| record.name.eq_ignore_ascii_case(block_name))?;
    if record.entity_handles.contains(&target) {
        return Some(document::types::Transform::identity());
    }

    visited.push(record.name.clone());
    let transform = record.entity_handles.iter().find_map(|handle| {
        let entity = document.get_entity(*handle)?;
        crate::scene::render_graph::entity_render_block_uses(document, entity, annotation_scale)
            .into_iter()
            .filter(|block_use| block_use.active)
            .find_map(|block_use| {
                let inner = block_entity_transform(
                    document,
                    &block_use.insert.block_name,
                    target,
                    visited,
                    annotation_scale,
                )?;
                Some(
                    inner.then(&crate::scene::render_graph::insert_transform_with_policy(
                        document,
                        &block_use.insert,
                        annotation_scale,
                        block_use.scale_policy,
                    )),
                )
            })
    });
    visited.pop();
    transform
}

/// The model-space active viewport is reserved as `*Active`, but that name is
/// case-insensitive in DXF/DWG — a file may store it as `*ACTIVE`. Match it
/// accordingly, otherwise an uppercased record reads as a *distinct* viewport:
/// on save it survives the "drop the old *Active" filter and sits next to the
/// fresh entry we add, so the file gets two overlapping full-window viewports
/// that render "one on top of the other". (#319)
fn is_active_vport_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("*Active")
}

/// The world point a named view is centred on. The VIEW record's centre is
/// in view (DCS) coordinates, an offset from its target in the view plane.
/// Views saved by earlier versions of this application stored the target
/// itself as the centre; that centre (equal to a non-zero target) is taken
/// as the target, not as an offset from it.
pub fn named_view_center(view: &document::tables::View) -> glam::DVec3 {
    use glam::{DQuat, DVec3};
    let target = DVec3::new(view.target.x, view.target.y, view.target.z);
    let (cx, cy) = (view.center.x, view.center.y);
    let tol = 1e-9 * target.length().max(1.0);
    let legacy = (target.x != 0.0 || target.y != 0.0)
        && (cx - target.x).abs() <= tol
        && (cy - target.y).abs() <= tol;
    if legacy {
        return target;
    }
    if view.twist_angle.abs() > 1e-12 {
        return target
            + Scene::view_rotation64(view.direction, view.twist_angle) * DVec3::new(cx, cy, 0.0);
    }
    let eye = DVec3::new(view.direction.x, view.direction.y, view.direction.z)
        .try_normalize()
        .unwrap_or(DVec3::Z);
    target + DQuat::from_rotation_arc(DVec3::Z, eye) * DVec3::new(cx, cy, 0.0)
}

impl Scene {
    /// A geometry mutation makes every fitted Model camera AABB stale. Clear
    /// both the live camera and inactive tile snapshots immediately so no view
    /// can clip against the old drawing until its bounds are refreshed.
    pub(super) fn invalidate_projection_bounds(&self) {
        self.epochs.projection_bounds_epoch.set(0);
        self.view_state.camera.borrow_mut().invalidate_model_bounds();
        for tile in self.view_state.model_tiles.borrow_mut().iter_mut() {
            tile.camera.invalidate_model_bounds();
        }
    }

    // ── Hit-test convenience: wire name → Handle ──────────────────────────

    pub fn handle_from_wire_name(name: &str) -> Option<Handle> {
        crate::scene::pipeline::wire_gpu::fast_parse_u64(name).map(Handle::new)
    }

    /// Restore camera to a named view from the document view table.
    pub fn restore_named_view(&mut self, view: &document::tables::View) {
        let before = {
            let cam = self.view_state.camera.borrow();
            (cam.rotation, cam.target, cam.distance)
        };
        self.restore_named_view_camera(view);
        let unchanged = {
            let cam = self.view_state.camera.borrow();
            cam.rotation.abs_diff_eq(before.0, 1e-6)
                && cam
                    .target
                    .abs_diff_eq(before.1, 1e-6 * before.1.length().max(1.0))
                && (cam.distance - before.2).abs() <= 1e-6 * before.2.abs().max(1.0)
        };
        // The model viewport takes a copy of the view's background; a view
        // without one clears it, unless the view is what the viewport already
        // shows (the reference leaves the viewport as it is then).
        if self.session.current_layout != "Model" && self.session.active_viewport.is_none() && view.paper_space {
            self.set_sheet_background(view);
        }
        if self.session.current_layout == "Model" {
            if view.background_handle.is_valid() || !unchanged {
                let background = copy_background(&mut self.session.document, view.background_handle);
                self.set_active_background(background);
            }
            if view.visual_style_handle.is_valid() {
                if let Some(handle) = self.active_tile_vport_handle() {
                    if let Some(value) =
                        self.session.document.vports.iter_mut().find(|v| v.handle == handle)
                    {
                        value.visual_style_handle = view.visual_style_handle;
                    }
                }
            }
        }
    }

    fn restore_named_view_camera(&mut self, view: &document::tables::View) {
        named_view_camera(view, &mut self.view_state.camera.borrow_mut());
        self.epochs.camera_generation += 1;
    }

    /// Restores a model-space view into a paper-space viewport: its camera,
    /// a copy of the view's background (or none) and the view's visual style.
    pub fn restore_named_view_in_viewport(
        &mut self,
        view: &document::tables::View,
        viewport: Handle,
    ) {
        let mut camera = self.navigation_camera();
        named_view_camera(view, &mut camera);
        self.apply_navigation_camera(camera);
        let background = copy_background(&mut self.session.document, view.background_handle);
        let mut old = Handle::NULL;
        if let Some(EntityType::Viewport(value)) = self.session.document.get_entity_mut(viewport) {
            old = std::mem::replace(&mut value.background_handle, background);
            if view.visual_style_handle.is_valid() {
                value.visual_style_handle = view.visual_style_handle;
            }
        }
        erase_background(&mut self.session.document, old);
        self.notify_viewport_changed(viewport);
        self.epochs.camera_generation += 1;
    }

    /// The paper-space viewport of the current layout takes a copy of a
    /// paper-space view's background (kept with the layout; the sheet itself
    /// is not drawn over).
    fn set_sheet_background(&mut self, view: &document::tables::View) {
        let sheet = self.current_layout_sheet_viewport_handle();
        let background = copy_background(&mut self.session.document, view.background_handle);
        let old = match self.session.document.get_entity_mut(sheet) {
            Some(EntityType::Viewport(value)) => {
                std::mem::replace(&mut value.background_handle, background)
            }
            _ => background,
        };
        erase_background(&mut self.session.document, old);
    }
}

/// Points a camera along a named view: direction, target and height.
fn named_view_camera(view: &document::tables::View, cam: &mut view::camera::Camera) {
    use glam::Vec3;
    {
        // The stored direction points from the target toward the eye.
        let eye_dir = Vec3::new(
            view.direction.x as f32,
            view.direction.y as f32,
            view.direction.z as f32,
        );
        let eye_dir = if eye_dir.length_squared() > 1e-10 {
            eye_dir.normalize()
        } else {
            Vec3::Z
        };
        // Build rotation: canonical eye is +Z, rotate to eye_dir.
        cam.rotation = glam::Quat::from_rotation_arc(Vec3::Z, eye_dir);
        cam.target = named_view_center(view);
        // Sync yaw/pitch from new rotation (for ViewCube).
        let pitch = eye_dir.z.clamp(-1.0, 1.0).asin();
        let yaw = eye_dir.x.atan2(eye_dir.y);
        cam.yaw = yaw;
        cam.pitch = pitch;
        // A twisted view turns about its axis as the shared view decoder
        // turns it (`camera_from_view_mode`).
        if view.twist_angle.abs() > 1e-12 {
            let yaw = if eye_dir.x.abs() < 1e-6 && eye_dir.y.abs() < 1e-6 {
                0.0
            } else {
                eye_dir.x.atan2(-eye_dir.y)
            };
            cam.rotation =
                view::camera::yaw_pitch_to_quat(yaw, pitch, -view.twist_angle as f32);
            cam.yaw = yaw;
        }
        // Derive distance from view height and fov.
        let h = view.height as f32;
        cam.distance = if h > 0.0 {
            h / (2.0 * (cam.fov_y * 0.5).tan())
        } else {
            cam.distance
        };
    }
}

impl Scene {
    /// The background the active model-space viewport shows (null for the
    /// drawing area colour).
    pub fn active_background(&self) -> Handle {
        if self.session.current_layout != "Model" {
            // Inside a viewport, that viewport's; the sheet's is not saved
            // with a paper-space view.
            return match self
                .session.active_viewport
                .and_then(|handle| self.session.document.get_entity(handle))
            {
                Some(EntityType::Viewport(value)) => value.background_handle,
                _ => Handle::NULL,
            };
        }
        self.active_tile_vport_handle()
            .and_then(|handle| {
                self.session.document
                    .vports
                    .iter()
                    .find(|value| value.handle == handle)
            })
            .map_or(Handle::NULL, |value| value.background_handle)
    }

    /// The visual style of the active Model tile's viewport record.
    pub fn active_visual_style(&self) -> Handle {
        if self.session.current_layout != "Model" {
            return match self
                .session.active_viewport
                .and_then(|handle| self.session.document.get_entity(handle))
            {
                Some(EntityType::Viewport(value)) => value.visual_style_handle,
                _ => Handle::NULL,
            };
        }
        self.active_tile_vport_handle()
            .and_then(|handle| {
                self.session.document
                    .vports
                    .iter()
                    .find(|value| value.handle == handle)
            })
            .map_or(Handle::NULL, |value| value.visual_style_handle)
    }

    /// Records the visual style named `name` on the active Model tile's
    /// viewport record, when the drawing has it.
    pub fn set_active_visual_style_named(&mut self, name: &str) {
        let style = self
            .session.document
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::VisualStyle(style) if style.description == name => {
                    Some(*handle)
                }
                _ => None,
            });
        let Some(style) = style else { return };
        if self.session.current_layout != "Model" {
            if let Some(handle) = self.session.active_viewport {
                if let Some(EntityType::Viewport(value)) = self.session.document.get_entity_mut(handle) {
                    value.visual_style_handle = style;
                }
            }
            return;
        }
        let Some(handle) = self.active_tile_vport_handle() else {
            return;
        };
        if let Some(value) = self
            .session.document
            .vports
            .iter_mut()
            .find(|value| value.handle == handle)
        {
            value.visual_style_handle = style;
        }
    }

    fn set_active_background(&mut self, background: Handle) {
        let Some(handle) = self.active_tile_vport_handle() else {
            return;
        };
        let Some(value) = self
            .session.document
            .vports
            .iter_mut()
            .find(|value| value.handle == handle)
        else {
            return;
        };
        let old = std::mem::replace(&mut value.background_handle, background);
        self.epochs.camera_generation += 1;
        if old != background {
            erase_background(&mut self.session.document, old);
        }
    }

    /// Save the current camera state into a new named view entry.
    /// Returns the view; caller must push it into document.views.
    pub fn current_as_named_view(&self, name: &str) -> document::tables::View {
        use document::types::Vector3;
        let cam = self.view_state.camera.borrow();
        let eye_dir = cam.rotation * glam::Vec3::Z;
        let height = cam.ortho_size() * 2.0;
        // The window's shape: the last rendered aspect ratio.
        let width = height * self.active_camera_aspect();
        let mut view = document::tables::View::new(name);
        // The centre is in view (DCS) coordinates, relative to the target.
        view.center = Vector3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        view.target = Vector3 {
            x: cam.target.x,
            y: cam.target.y,
            z: cam.target.z,
        };
        view.direction = Vector3 {
            x: eye_dir.x as f64,
            y: eye_dir.y as f64,
            z: eye_dir.z as f64,
        };
        view.height = height as f64;
        view.width = width as f64;
        view.lens_length = 50.0;
        view.front_clip = 0.0;
        view.back_clip = 0.0;
        // A plan view keeps how far it is turned (a plan view of a rotated
        // UCS): its rotation is then one about Z alone. The camera holds the
        // turn in single precision, so a turn below that reads as none.
        let tau = std::f64::consts::TAU;
        let twist = (-2.0 * f64::from(cam.rotation.z).atan2(f64::from(cam.rotation.w)))
            .rem_euclid(tau);
        view.twist_angle = if eye_dir.z > 1.0 - 1e-6 && twist.min(tau - twist) > 1e-6 {
            twist
        } else {
            0.0
        };
        // OCS saves an orthographic model view, not a perspective camera.
        view.perspective = false;
        view
    }

    /// Zoom the active view in/out by a percentage.
    /// factor > 1 = zoom out, factor < 1 = zoom in.
    pub fn zoom_camera(&mut self, factor: f32) {
        if self.session.active_viewport.is_some() && self.session.current_layout != "Model" {
            self.scale_active_viewport(factor as f64, None);
            self.epochs.camera_generation += 1;
            return;
        }
        let mut cam = self.view_state.camera.borrow_mut();
        cam.distance = (cam.distance * factor).max(0.001);
        drop(cam);
        self.epochs.camera_generation += 1;
    }

    /// Save the active view immediately before a navigation operation. The
    /// paper-space camera and an entered floating viewport use different state,
    /// so the snapshot records whichever one currently owns navigation.
    pub fn remember_current_view(&mut self) {
        let layout = self.session.current_layout.clone();
        if let Some(handle) = self.session.active_viewport {
            if let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) {
                self.view_state.previous_view = Some(ViewSnapshot::Floating {
                    layout,
                    handle,
                    viewport: viewport.clone(),
                });
                return;
            }
        }
        self.view_state.previous_view = Some(ViewSnapshot::Main {
            layout,
            tile: self.view_state.active_model_tile.get(),
            camera: self.view_state.camera.borrow().clone(),
        });
    }

    /// Swap the active view with the most recently remembered one. Keeping the
    /// displaced current view makes repeated ZOOM Previous calls toggle cleanly
    /// between the last two views.
    pub fn restore_previous_view(&mut self) -> bool {
        let Some(snapshot) = self.view_state.previous_view.take() else {
            return false;
        };
        match snapshot {
            ViewSnapshot::Main {
                layout,
                tile,
                camera,
            } if self.session.active_viewport.is_none()
                && self.session.current_layout == layout
                && (layout != "Model" || self.view_state.active_model_tile.get() == tile) =>
            {
                let current = ViewSnapshot::Main {
                    layout,
                    tile,
                    camera: self.view_state.camera.borrow().clone(),
                };
                *self.view_state.camera.borrow_mut() = camera;
                self.view_state.previous_view = Some(current);
                self.epochs.camera_generation += 1;
                true
            }
            ViewSnapshot::Floating {
                layout,
                handle,
                viewport,
            } if self.session.current_layout == layout && self.session.active_viewport == Some(handle) => {
                let Some(EntityType::Viewport(current)) = self.session.document.get_entity(handle) else {
                    self.view_state.previous_view = Some(ViewSnapshot::Floating {
                        layout,
                        handle,
                        viewport,
                    });
                    return false;
                };
                if current.status.locked {
                    self.view_state.previous_view = Some(ViewSnapshot::Floating {
                        layout,
                        handle,
                        viewport,
                    });
                    return false;
                }
                let current = current.clone();
                if let Some(EntityType::Viewport(destination)) =
                    self.session.document.get_entity_mut(handle)
                {
                    destination.view_center = viewport.view_center;
                    destination.view_direction = viewport.view_direction;
                    destination.view_target = viewport.view_target;
                    destination.lens_length = viewport.lens_length;
                    destination.front_clip_z = viewport.front_clip_z;
                    destination.back_clip_z = viewport.back_clip_z;
                    destination.view_height = viewport.view_height;
                    destination.twist_angle = viewport.twist_angle;
                    destination.custom_scale = viewport.custom_scale;
                    destination.status.perspective = viewport.status.perspective;
                }
                self.view_state.previous_view = Some(ViewSnapshot::Floating {
                    layout,
                    handle,
                    viewport: current,
                });
                self.epochs.camera_generation += 1;
                true
            }
            snapshot => {
                self.view_state.previous_view = Some(snapshot);
                false
            }
        }
    }

    /// Refresh model bounds without moving the live camera. Reusing `fit_all`
    /// keeps projection framing on the same visibility and outlier filters as
    /// Zoom Extents instead of accepting every finite cached AABB.
    pub fn refresh_projection_bounds(&mut self) {
        if self.session.current_layout != "Model"
            || self.session.active_viewport.is_some()
            || (self.epochs.projection_bounds_epoch.get() == self.epochs.geometry_epoch
                && self.view_state.camera.borrow().fitted_model_bounds().is_some())
        {
            return;
        }

        let saved_camera = self.view_state.camera.borrow().clone();
        let saved_generation = self.epochs.camera_generation;
        self.view_state.camera.borrow_mut().invalidate_model_bounds();
        self.fit_all();
        let refreshed = self.view_state.camera.borrow().fitted_model_bounds();
        *self.view_state.camera.borrow_mut() = saved_camera;
        self.epochs.camera_generation = saved_generation;

        if let Some((min, max)) = refreshed {
            self.view_state.camera.borrow_mut().fit_depth_to_bounds_f64(min, max);
            self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        }
    }

    /// Switch the live camera projection without changing its target or
    /// orientation. Model layout bounds are refreshed first so perspective eye
    /// distance accounts for the current, visible drawing depth.
    pub fn set_projection_preserving_frame(
        &mut self,
        projection: view::camera::Projection,
    ) -> bool {
        if self.view_state.camera.borrow().projection == projection {
            return false;
        }

        self.refresh_projection_bounds();

        let aspect = self.active_camera_aspect();
        self.view_state.camera
            .borrow_mut()
            .set_projection_preserving_frame(projection, aspect);
        self.epochs.camera_generation += 1;
        true
    }

    /// The plan view's window: its centre and its width and height in world
    /// units, and the world size of one screen pixel (zero before the first
    /// frame).
    pub fn view_window(&self) -> ([f64; 2], [f64; 2], f64) {
        let aspect = f64::from(self.active_camera_aspect());
        let camera = self.view_state.camera.borrow();
        let height = 2.0 * f64::from(camera.ortho_size());
        let pixel = self.world_per_pixel().map_or(0.0, f64::from);
        (
            [camera.target.x, camera.target.y],
            [height * aspect, height],
            pixel,
        )
    }

    /// Aspect ratio of the active camera's actual render rectangle. Model
    /// panes are separate shader widgets, so the full-canvas render aspect is
    /// wrong whenever a tiled viewport is active.
    pub(super) fn active_camera_aspect(&self) -> f32 {
        if self.session.current_layout == "Model" {
            let (canvas_w, canvas_h) = self.selection.borrow().view.vp_size;
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            if let Some(tile) = tiles.get(active) {
                let width = tile.rect.width * canvas_w;
                let height = tile.rect.height * canvas_h;
                if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                    return width / height;
                }
            }
        }
        self.view_state.last_render_aspect.get().max(0.01)
    }

    /// Pixel size of the active camera's render rectangle: the active model
    /// pane, or the whole canvas in a layout. `None` before the first frame.
    pub(super) fn active_camera_pixels(&self) -> Option<(f32, f32)> {
        let (canvas_w, canvas_h) = self.selection.borrow().view.vp_size;
        let (width, height) = if self.session.current_layout == "Model" {
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            match tiles.get(active) {
                Some(tile) => (tile.rect.width * canvas_w, tile.rect.height * canvas_h),
                None => (canvas_w, canvas_h),
            }
        } else {
            (canvas_w, canvas_h)
        };
        (width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0)
            .then_some((width, height))
    }

    /// `min..max` grown so that, fitted to the whole model view, it shows
    /// in the largest part of the view `fit_cover` leaves free (a plan view
    /// only; otherwise as given).
    fn uncovered(&self, min: glam::DVec3, max: glam::DVec3) -> (glam::DVec3, glam::DVec3) {
        let Some([cx, cy, cw, ch]) = self.view_state.fit_cover.get() else { return (min, max) };
        if self.session.active_viewport.is_some() || self.session.current_layout != "Model" {
            return (min, max);
        }
        {
            let cam = self.view_state.camera.borrow();
            if !matches!(cam.projection, super::view::camera::Projection::Orthographic)
                || (cam.rotation * glam::Vec3::NEG_Z).z > -0.9999
                || (cam.rotation * glam::Vec3::X).x < 0.9999
            {
                return (min, max);
            }
        }
        let (vw, vh) = self.selection.borrow().view.vp_size;
        let (vw, vh) = (f64::from(vw), f64::from(vh));
        let (x0, y0) = (f64::from(cx).clamp(0.0, vw), f64::from(cy).clamp(0.0, vh));
        let (x1, y1) = (f64::from(cx + cw).clamp(0.0, vw), f64::from(cy + ch).clamp(0.0, vh));
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 || vw < 2.0 || vh < 2.0 {
            return (min, max);
        }
        let (bw, bh) = ((max.x - min.x).max(1e-9), (max.y - min.y).max(1e-9));
        // Left, right, above and below the pallet: the one showing the box
        // largest.
        let best = [[0.0, 0.0, x0, vh], [x1, 0.0, vw, vh], [0.0, 0.0, vw, y0], [0.0, y1, vw, vh]]
            .into_iter()
            .filter(|r| r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0)
            .map(|r| ((bw / (r[2] - r[0])).max(bh / (r[3] - r[1])), r))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((s, [fx0, fy0, fx1, fy1])) = best else { return (min, max) };
        let c = (min + max) / 2.0;
        let centre = glam::DVec3::new(
            c.x + s * (vw / 2.0 - (fx0 + fx1) / 2.0),
            c.y - s * (vh / 2.0 - (fy0 + fy1) / 2.0),
            c.z,
        );
        let half = glam::DVec3::new(bw * vw / (fx1 - fx0) / 2.0, bh * vh / (fy1 - fy0) / 2.0, (max.z - min.z) / 2.0);
        (centre - half, centre + half)
    }

    /// Fit the camera to a world-space bounding box (corners p1, p2).
    /// Double precision: at survey coordinates an f32 corner moves by
    /// centimetres, which is a large part of a close zoom.
    pub fn zoom_to_window(&mut self, p1: impl Into<glam::DVec3>, p2: impl Into<glam::DVec3>) {
        let (p1, p2) = (p1.into(), p2.into());
        let min = p1.min(p2);
        let max = p1.max(p2);
        if min == max {
            return;
        }
        if self.session.active_viewport.is_some() && self.session.current_layout != "Model" {
            self.fit_active_viewport_to_window(min, max);
            return;
        }
        let (min, max) = self.uncovered(min, max);
        let aspect = self.active_camera_aspect();
        let mut camera = self.view_state.camera.borrow_mut();
        let known = camera.known_depth_bounds();
        camera.fit_to_bounds_f64(min, max, aspect);
        camera.keep_depth_bounds(known);
        drop(camera);
        self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        self.epochs.camera_generation += 1;
    }

    /// Fit the active view to the rendered bounds of the supplied entities.
    /// Returns false when the selection has no finite visible geometry.
    pub fn zoom_to_entities(&mut self, handles: &[Handle]) -> bool {
        let fallback_z = self.active_camera_target().z;
        let mut wires = self.wire_models_for(handles);
        wires.retain(|wire| {
            let entity = Self::handle_from_wire_name(&wire.name)
                .and_then(|handle| self.session.document.get_entity(handle));
            !is_insertion_marker(entity, wire)
        });
        let mut bounds = rendered_wire_bounds(&wires, fallback_z);

        for handle in handles {
            let Some(mesh) = self.models.meshes.get(handle) else {
                continue;
            };
            let [x0, y0, x1, y1] = mesh.world_aabb;
            let [z0, z1] = mesh.z_aabb;
            let mesh_min = glam::DVec3::new(x0 as f64, y0 as f64, z0 as f64);
            let mesh_max = glam::DVec3::new(x1 as f64, y1 as f64, z1 as f64);
            if !mesh_min.is_finite() || !mesh_max.is_finite() {
                continue;
            }
            bounds = Some(match bounds {
                Some((min, max)) => (min.min(mesh_min), max.max(mesh_max)),
                None => (mesh_min, mesh_max),
            });
        }

        let Some((min, max)) = bounds else {
            return false;
        };
        self.fit_active_view(min, max)
    }

    /// Fit the active view (model camera or the active viewport) to a world box.
    fn fit_active_view(&mut self, mut min: glam::DVec3, mut max: glam::DVec3) -> bool {
        if min == max {
            min -= glam::DVec3::splat(1.0);
            max += glam::DVec3::splat(1.0);
        }
        if !min.is_finite() || !max.is_finite() {
            return false;
        }
        if self.session.active_viewport.is_some() {
            return self.fit_active_viewport_to_bounds(min, max);
        }
        let (min, max) = self.uncovered(min, max);
        let aspect = self.active_camera_aspect();
        let pixels = self.active_camera_pixels();
        let mut camera = self.view_state.camera.borrow_mut();
        let known = camera.known_depth_bounds();
        camera.fit_to_bounds_bordered(min, max, aspect, pixels);
        camera.keep_depth_bounds(known);
        drop(camera);
        self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        self.epochs.camera_generation += 1;
        true
    }

    /// Bring one rendered entity into view: centre on it, keeping zoom
    /// distance, orientation and viewport scale, or with `zoom` also fit the
    /// view around it with room for its surroundings.
    pub fn focus_camera_on_entity(&mut self, handle: Handle, zoom: FindZoom) -> bool {
        let fallback_z = self.active_camera_target().z;
        let wires = self.wire_models_for(&[handle]);
        let Some(bounds) = rendered_wire_bounds(&wires, fallback_z) else {
            return false;
        };
        self.focus_active_camera_on(bounds, zoom)
    }

    fn focus_active_camera_on(
        &mut self,
        (min, max): (glam::DVec3, glam::DVec3),
        zoom: FindZoom,
    ) -> bool {
        let center = (min + max) * 0.5;
        match zoom {
            FindZoom::Center => self.center_active_camera_on(center),
            // The view is 24 text heights tall, centred on the text.
            FindZoom::TextHeight(height) => {
                let half = glam::DVec3::new(0.0, 12.0 * height.max(1e-6), 0.0);
                self.fit_active_view(center - half, center + half)
            }
            // An object without a text height (a hyperlink): a view 20 times
            // its size, the object in the upper part where the link's tip
            // leaves room below it.
            FindZoom::Object => {
                let size = (max - min).max_element().max(0.5);
                let at = center - glam::DVec3::new(0.0, 5.0 * size, 0.0);
                let half = glam::DVec3::new(0.0, 10.0 * size, 0.0);
                self.fit_active_view(at - half, at + half)
            }
        }
    }

    /// Focus on one concrete attribute value attached to an INSERT rather
    /// than on the complete block extents.
    pub fn focus_camera_on_insert_attribute(
        &mut self,
        insert: Handle,
        index: usize,
        zoom: FindZoom,
    ) -> bool {
        let (attribute, fallback) = {
            let Some(EntityType::Insert(entity)) = self.session.document.get_entity(insert) else {
                return false;
            };
            let Some(attribute) = entity.attributes.get(index) else {
                return false;
            };
            (
                EntityType::AttributeEntity(attribute.clone()),
                glam::DVec3::new(
                    attribute.insertion_point.x,
                    attribute.insertion_point.y,
                    attribute.insertion_point.z,
                ),
            )
        };
        let wires = self.tessellate_one(&attribute);
        let bounds = rendered_wire_bounds(&wires, fallback.z).unwrap_or((fallback, fallback));
        self.focus_active_camera_on(bounds, zoom)
    }

    /// Focus on a text entity stored in a block definition, transformed
    /// through the concrete visible INSERT occurrence that FIND is visiting.
    pub fn focus_camera_on_block_entity(
        &mut self,
        insert: Handle,
        entity: Handle,
        zoom: FindZoom,
    ) -> bool {
        let (source, transform) = {
            let Some(EntityType::Insert(insert_entity)) = self.session.document.get_entity(insert) else {
                return false;
            };
            let Some(source) = self.session.document.get_entity(entity) else {
                return false;
            };
            let mut visited = Vec::new();
            let Some(inner) = block_entity_transform(
                &self.session.document,
                &insert_entity.block_name,
                entity,
                &mut visited,
                self.display_settings.annotation_scale,
            ) else {
                return false;
            };
            (
                source.clone(),
                inner.then(&crate::scene::render_graph::insert_transform_at_scale(
                    &self.session.document,
                    insert_entity,
                    self.display_settings.annotation_scale,
                )),
            )
        };

        let fallback_z = self.active_camera_target().z;
        let wires = self.tessellate_one(&source);
        let Some((lo, hi)) = rendered_wire_bounds(&wires, fallback_z) else {
            return false;
        };
        let mut min = glam::DVec3::splat(f64::INFINITY);
        let mut max = glam::DVec3::splat(f64::NEG_INFINITY);
        for corner in 0..8 {
            let pick = |bit: usize, lo: f64, hi: f64| if corner & bit == 0 { lo } else { hi };
            let world = transform.apply(document::types::Vector3::new(
                pick(1, lo.x, hi.x),
                pick(2, lo.y, hi.y),
                pick(4, lo.z, hi.z),
            ));
            let world = glam::DVec3::new(world.x, world.y, world.z);
            min = min.min(world);
            max = max.max(world);
        }
        self.focus_active_camera_on((min, max), zoom)
    }

    fn active_camera_target(&self) -> glam::DVec3 {
        self.session.active_viewport
            .and_then(|handle| self.camera_for_viewport(handle))
            .map_or_else(|| self.view_state.camera.borrow().target, |camera| camera.target)
    }

    fn center_active_camera_on(&mut self, center: glam::DVec3) -> bool {
        if !center.is_finite() {
            return false;
        }
        if let Some(handle) = self.session.active_viewport {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity_mut(handle) else {
                return false;
            };
            if viewport.status.locked {
                return false;
            }
            viewport.view_target.x = center.x;
            viewport.view_target.y = center.y;
            viewport.view_target.z = center.z;
            self.notify_viewport_changed(handle);
        } else {
            self.view_state.camera.borrow_mut().target = center;
        }
        self.epochs.camera_generation += 1;
        true
    }

    /// Apply camera state from a document View table entry, through the shared
    /// `camera_from_view` decoder so the twist round-trips like every other
    /// saved view. `model_space`: if true, subtracts world_offset from target
    /// (wire-space); paper-space entries carry no offset.
    fn apply_camera_from_view_entry(
        &mut self,
        view: &document::tables::View,
        model_space: bool,
    ) -> bool {
        let _ = model_space;
        let Some(cam) = self.camera_from_view_mode(
            view.direction,
            view.target,
            document::types::Vector2 {
                x: view.center.x,
                y: view.center.y,
            },
            view.height,
            view.twist_angle,
            view.perspective,
            view.lens_length,
        ) else {
            return false;
        };
        *self.view_state.camera.borrow_mut() = cam;
        self.epochs.camera_generation += 1;
        true
    }

    /// Set the model-space camera from the VPORT table's *Active entry.
    /// Returns true if the entry was found and the camera was set.
    fn apply_active_vport_camera(&mut self) -> bool {
        // Restore the single tile's visual style + grid/snap from the *Active
        // entry, independent of where the camera itself comes from below.
        let metric = self.drawing_is_metric();
        if let Some(vp) = self
            .session.document
            .vports
            .iter()
            .find(|v| is_active_vport_name(&v.name))
        {
            let mode = vp.render_mode;
            let (grid_on, snap_on) = (vp.grid_on, vp.snap_on);
            let spacing = ViewSpacing::of_vport(vp, metric);
            let geo_map = live_map::GeoMapMode::of_viewport(&self.session.document, vp.handle);
            let mut tiles = self.view_state.model_tiles.borrow_mut();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            if let Some(t) = tiles.get_mut(active) {
                t.render_mode = mode;
                t.grid_on = grid_on;
                t.snap_on = snap_on;
                t.spacing = spacing;
                t.geo_map = geo_map;
            }
        }
        // Restore from the standard *Active VPORT entry. (Earlier builds also
        // wrote an app-specific "OpenCADStudio_Camera_Model" View record and
        // preferred it here — that polluted the file for other CAD programs and
        // is no longer written or read; the view round-trips fine via VPORT.)
        let vp = match self
            .session.document
            .vports
            .iter()
            .find(|v| is_active_vport_name(&v.name))
        {
            Some(v) => v.clone(),
            None => return false,
        };
        let Some(new_cam) = self.camera_from_vport(&vp) else {
            return false;
        };
        *self.view_state.camera.borrow_mut() = new_cam;
        self.epochs.camera_generation += 1;
        true
    }

    /// The rotation of a camera looking along `view_direction`, turned by
    /// `twist`, in f64: the camera's own (`camera_from_view_mode`) is f32.
    pub(super) fn view_rotation64(
        view_direction: document::types::Vector3,
        twist: f64,
    ) -> glam::DQuat {
        let vd64 = glam::DVec3::new(view_direction.x, view_direction.y, view_direction.z)
            .normalize_or(glam::DVec3::Z);
        let yaw64 = if vd64.x.abs() < 1e-6 && vd64.y.abs() < 1e-6 {
            0.0
        } else {
            vd64.x.atan2(-vd64.y)
        };
        view::camera::yaw_pitch_to_dquat(yaw64, vd64.z.clamp(-1.0, 1.0).asin(), -twist)
    }

    /// Decode a saved view into a `Camera`. This is the single shared decoder
    /// for both a model-space VPORT table entry (tiled) and a paper-space
    /// VIEWPORT entity (floating): tiled vs floating only changes *where* the
    /// fields come from and the floating auto-fit fallback — the projection
    /// math (view direction → yaw/pitch, twist → roll, view_center fold,
    /// view_height → distance) is identical, so it lives here once. Callers pass
    /// their already-effective `view_target` / `view_center` / `view_height`.
    ///
    /// Returns `None` for a zero `view_height` (an uninitialised entry).
    pub(super) fn camera_from_view_mode(
        &self,
        view_direction: document::types::Vector3,
        view_target: document::types::Vector3,
        view_center: document::types::Vector2,
        view_height: f64,
        twist: f64,
        perspective: bool,
        lens_length: f64,
    ) -> Option<Camera> {
        if view_height.abs() < 1e-9 {
            return None;
        }
        let vd = glam::Vec3::new(
            view_direction.x as f32,
            view_direction.y as f32,
            view_direction.z as f32,
        )
        .normalize_or(glam::Vec3::Z);
        let pitch = vd.z.clamp(-1.0, 1.0).asin();
        // view_dir = (sin(yaw)*cos(pitch), -cos(yaw)*cos(pitch), sin(pitch))
        // → yaw = atan2(x, -y), but when looking straight up/down cos(pitch)≈0
        //   both x and y are near zero and atan2(0, -0.0) = π due to IEEE 754.
        let yaw = if vd.x.abs() < 1e-6 && vd.y.abs() < 1e-6 {
            0.0_f32 // plan/nadir view: yaw is undefined, default to 0
        } else {
            vd.x.atan2(-vd.y)
        };
        // The saved view can carry a twist (rotation about the view axis), set
        // when the view was aligned to a rotated UCS. The twist is the angle
        // that rotates world-X onto screen-right, so the world direction that
        // ends up horizontal is its negative; feed that in as the camera roll
        // so the drawing opens square, the way it was saved, instead of in raw
        // world orientation (which looks tilted).
        let rotation = view::camera::yaw_pitch_to_quat(yaw, pitch, -twist as f32);
        // view_target is WCS; wire-space subtracts world_offset. view_center is
        // a DCS (screen-plane) offset, so fold it through the view basis.
        // Keep the target in f64: casting it to f32 first quantizes the camera
        // to ~0.5 m at UTM scale, so panning/zooming inside a floating viewport
        // (which nudges view_target by sub-metre f64 steps) made the content
        // jump on the f32 grid.
        let base = glam::DVec3::new(view_target.x, view_target.y, view_target.z);
        // The axes that carry view_center stay f64 too: a view saved with its
        // target far from the drawing stores a view_center hundreds of
        // millions of units long, and f32 axes, true to ~1e-7, then misplace
        // the content by tens of units.
        let rotation64 = Self::view_rotation64(view_direction, twist);
        let target = base
            + rotation64 * glam::DVec3::X * view_center.x
            + rotation64 * glam::DVec3::Y * view_center.y;
        let lens_length = lens_length.max(1.0) as f32;
        // The saved-view convention uses a 24 mm vertical aperture. This is
        // the inverse of the projection path's documented
        // `distance = view_height * lens / 24` relation.
        let fov_y = 2.0 * (12.0 / lens_length).atan();
        let distance = ((view_height as f32 / 2.0) / (fov_y * 0.5).tan()).max(0.001);
        Some(Camera {
            target,
            rotation,
            distance,
            fov_y,
            lens: lens_length,
            projection: if perspective {
                view::camera::Projection::Perspective
            } else {
                view::camera::Projection::Orthographic
            },
            yaw,
            pitch,
            // Sized from the saved view height (not a zoom-scaled range) so a
            // restored view keeps stable depth precision. A THIN projection —
            // e.g. a model-documentation section/side view whose cut plane sits
            // half an object-depth from the view target — has content much
            // deeper than its visible height, so the depth half-range must be a
            // generous multiple: `×4` clipped a section view's outline that was
            // ~6× the view height deep. Orthographic depth precision is linear,
            // so the wide range costs no z-fighting.
            depth_half_range: (view_height as f32 * 64.0).max(1.0),
            // A restored view has no model AABB yet; `fit_depth_to_saved_extents`
            // fills it in from $EXTMIN/$EXTMAX right after, so the near/far tracks
            // the eye direction once the view is orbited.
            model_bounds: None,
            stale_bounds: None,
            clip_depth: (None, None),
        })
    }

    /// Decode a VPort table entry (model-space tiled view) into a `Camera`.
    fn camera_from_vport(&self, vp: &document::tables::VPort) -> Option<Camera> {
        self.camera_from_view_mode(
            vp.view_direction,
            vp.view_target,
            vp.view_center,
            vp.view_height,
            vp.view_twist,
            vp.perspective,
            vp.lens_length,
        )
    }

    fn apply_camera_to_vport(
        &self,
        entry: &mut document::tables::VPort,
        cam: &Camera,
        lower_left: document::types::Vector2,
        upper_right: document::types::Vector2,
    ) {
        let view_dir = cam.rotation * glam::Vec3::Z;
        let view_height = cam.ortho_size() * 2.0;
        let target_wcs = document::types::Vector3 {
            x: cam.target.x,
            y: cam.target.y,
            z: cam.target.z,
        };
        entry.lower_left = lower_left;
        entry.upper_right = upper_right;
        entry.view_target = target_wcs;
        entry.view_direction = stored_view_direction(view_dir);
        entry.view_height = view_height as f64;
        let (canvas_width, canvas_height) = self.selection.borrow().view.vp_size;
        let viewport_width = (upper_right.x - lower_left.x).abs() * canvas_width as f64;
        let viewport_height = (upper_right.y - lower_left.y).abs() * canvas_height as f64;
        if viewport_width > 1e-9 && viewport_height > 1e-9 {
            entry.aspect_ratio = viewport_width / viewport_height;
        }
        entry.perspective = cam.projection == view::camera::Projection::Perspective;
        entry.lens_length = cam.lens as f64;
        entry.view_center = document::types::Vector2::ZERO;
        // Stored twist = -roll, matching the decoder (roll = -twist).
        entry.view_twist = -cam.roll() as f64;
    }

    fn vport_rect_matches(
        entry: &document::tables::VPort,
        lower_left: document::types::Vector2,
        upper_right: document::types::Vector2,
    ) -> bool {
        const EPSILON: f64 = 1e-5;
        (entry.lower_left.x - lower_left.x).abs() <= EPSILON
            && (entry.lower_left.y - lower_left.y).abs() <= EPSILON
            && (entry.upper_right.x - upper_right.x).abs() <= EPSILON
            && (entry.upper_right.y - upper_right.y).abs() <= EPSILON
    }

    fn vport_contains_rect_center(
        entry: &document::tables::VPort,
        lower_left: document::types::Vector2,
        upper_right: document::types::Vector2,
    ) -> bool {
        const EPSILON: f64 = 1e-5;
        let center_x = (lower_left.x + upper_right.x) * 0.5;
        let center_y = (lower_left.y + upper_right.y) * 0.5;
        center_x >= entry.lower_left.x - EPSILON
            && center_x <= entry.upper_right.x + EPSILON
            && center_y >= entry.lower_left.y - EPSILON
            && center_y <= entry.upper_right.y + EPSILON
    }

    /// Convert a `ModelTile`'s normalized iced rectangle (top-left origin) to
    /// the (lower_left, upper_right) pair the VPort table uses (bottom-left
    /// origin).
    fn tile_rect_to_vport(
        rect: iced::Rectangle,
    ) -> (document::types::Vector2, document::types::Vector2) {
        let lower_left = document::types::Vector2 {
            x: rect.x as f64,
            y: (1.0 - rect.y - rect.height) as f64,
        };
        let upper_right = document::types::Vector2 {
            x: (rect.x + rect.width) as f64,
            y: (1.0 - rect.y) as f64,
        };
        (lower_left, upper_right)
    }

    /// Inverse of `tile_rect_to_vport`.
    fn vport_to_tile_rect(
        lower_left: document::types::Vector2,
        upper_right: document::types::Vector2,
    ) -> iced::Rectangle {
        iced::Rectangle {
            x: lower_left.x as f32,
            y: (1.0 - upper_right.y) as f32,
            width: (upper_right.x - lower_left.x) as f32,
            height: (upper_right.y - lower_left.y) as f32,
        }
    }

    /// Restore model tiles from duplicate `*Active` VPort entries.
    /// Returns true on success — the caller skips `apply_active_vport_camera`
    /// in that case because the active tile's camera has already been loaded
    /// into `self.camera`.
    fn restore_model_tiles_from_vports(&mut self) -> bool {
        let active_vports: Vec<document::tables::VPort> = self
            .session.document
            .vports
            .iter()
            .filter(|v| is_active_vport_name(&v.name))
            .cloned()
            .collect();

        if active_vports.len() <= 1 {
            return false;
        }

        let metric = self.drawing_is_metric();
        // The entries are in another order than the panes were (the active one
        // is first), and they hold neither the 2D lock nor the hidden point
        // clouds: find them by the rectangle.
        let old_tiles = self.view_state.model_tiles.borrow().clone();
        let of_session = |vp: &document::tables::VPort| {
            old_tiles
                .iter()
                .find(|tile| {
                    let (ll, ur) = Self::tile_rect_to_vport(tile.rect);
                    Self::vport_rect_matches(vp, ll, ur)
                })
                .map(|tile| (tile.plan_lock.clone(), Arc::clone(&tile.hidden_clouds), Arc::clone(&tile.cloud_look)))
                .unwrap_or_default()
        };
        let tiles: Vec<ModelTile> = active_vports
            .iter()
            .filter_map(|vp| {
                let (plan_lock, hidden_clouds, cloud_look) = of_session(vp);
                self.camera_from_vport(vp).map(|cam| ModelTile {
                    rect: Self::vport_to_tile_rect(vp.lower_left, vp.upper_right),
                    camera: cam,
                    render_mode: vp.render_mode,
                    grid_on: vp.grid_on,
                    snap_on: vp.snap_on,
                    spacing: ViewSpacing::of_vport(vp, metric),
                    plan_lock,
                    hidden_clouds,
                    cloud_look,
                    geo_map: live_map::GeoMapMode::of_viewport(&self.session.document, vp.handle),
                })
            })
            .collect();

        if tiles.len() <= 1 {
            return false;
        }

        let active_cam = tiles[0].camera.clone();
        *self.view_state.model_tiles.borrow_mut() = tiles;
        self.view_state.active_model_tile.set(0);
        *self.view_state.camera.borrow_mut() = active_cam;
        self.epochs.projection_bounds_epoch.set(0);
        // Rebuild the pane_grid layout from the restored tile rects so the panes
        // match (the renderer / input iterate panes, not tiles).
        self.rebuild_panes_from_tiles();
        self.epochs.camera_generation += 1;
        true
    }

    /// Index of the current model pane's record, independent of record ordering.
    fn ucs_follow_vport_index(&self) -> Option<usize> {
        let rect = self
            .view_state.model_tiles
            .borrow()
            .get(self.view_state.active_model_tile.get())
            .map(|t| t.rect);
        let bounds = rect.map(Self::tile_rect_to_vport);
        self.session.document
            .vports
            .iter()
            .enumerate()
            .find_map(|(index, entry)| {
                (is_active_vport_name(&entry.name)
                    && bounds.is_none_or(|(ll, ur)| Self::vport_rect_matches(entry, ll, ur)))
                .then_some(index)
            })
    }

    /// Read the persisted per-viewport UCSFOLLOW bit. Paper space itself never follows.
    pub fn ucs_follow(&self) -> bool {
        if let Some(handle) = self.session.active_viewport {
            return matches!(self.session.document.get_entity(handle),
                Some(document::EntityType::Viewport(vp)) if vp.status.ucs_follow);
        }
        if self.session.current_layout != "Model" {
            return false;
        }
        self.ucs_follow_vport_index()
            .and_then(|index| self.session.document.vports.iter().nth(index))
            .is_some_and(|vp| vp.ucsfollow)
    }

    pub fn set_ucs_follow(&mut self, enabled: bool) {
        if let Some(handle) = self.session.active_viewport {
            if let Some(document::EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) {
                vp.status.ucs_follow = enabled;
            }
        } else if self.session.current_layout == "Model" {
            // Materialize current panes first; saving them preserves the bit by
            // matching their rectangles, even when the active pane is reordered.
            self.save_model_tiles_to_vports();
            if self.ucs_follow_vport_index().is_none() {
                self.session.document
                    .vports
                    .add_or_replace(document::tables::VPort::new("*Active"));
            }
            if let Some(index) = self.ucs_follow_vport_index() {
                if let Some(vp) = self.session.document.vports.iter_mut().nth(index) {
                    vp.ucsfollow = enabled;
                }
            }
        }
    }

    /// Persist model tiles as duplicate `*Active` VPort entries.
    fn save_model_tiles_to_vports(&mut self) {
        // Stash the live camera into the active tile so the about-to-write
        // snapshot reflects the user's most recent orbit / pan / zoom.
        {
            let live_cam = self.view_state.camera.borrow().clone();
            let mut tiles = self.view_state.model_tiles.borrow_mut();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            if let Some(t) = tiles.get_mut(active) {
                t.camera = live_cam;
            }
        }

        let table_handle = self.session.document.vports.handle();
        let mut active_vports: Vec<document::tables::VPort> = self
            .session.document
            .vports
            .iter()
            .filter(|v| is_active_vport_name(&v.name))
            .cloned()
            .collect();
        let source_vports = active_vports.clone();
        let inherited_vport = active_vports.first().cloned();
        let preserved_vps: Vec<document::tables::VPort> = self
            .session.document
            .vports
            .iter()
            .filter(|v| !is_active_vport_name(&v.name))
            .cloned()
            .collect();
        let mut new_vports = document::tables::Table::with_handle(table_handle);
        for vp in preserved_vps {
            new_vports.add_or_replace(vp);
        }
        self.session.document.vports = new_vports;

        let tiles = self.view_state.model_tiles.borrow().clone();
        if tiles.is_empty() {
            return;
        }

        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        let mut ordered_tiles = Vec::with_capacity(tiles.len());
        ordered_tiles.push(tiles[active].clone());
        for (i, tile) in tiles.iter().enumerate() {
            if i != active {
                ordered_tiles.push(tile.clone());
            }
        }

        let metric = self.drawing_is_metric();
        let mut scene_objects_changed = false;
        for tile in ordered_tiles {
            let (ll, ur) = Self::tile_rect_to_vport(tile.rect);
            let exact = active_vports
                .iter()
                .position(|entry| Self::vport_rect_matches(entry, ll, ur));
            let inherited = exact.or_else(|| {
                active_vports
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| Self::vport_contains_rect_center(entry, ll, ur))
                    .min_by(|(_, left), (_, right)| {
                        let left_area = (left.upper_right.x - left.lower_left.x)
                            * (left.upper_right.y - left.lower_left.y);
                        let right_area = (right.upper_right.x - right.lower_left.x)
                            * (right.upper_right.y - right.lower_left.y);
                        left_area.total_cmp(&right_area)
                    })
                    .map(|(index, _)| index)
            });
            let mut entry = inherited
                .map(|index| active_vports.remove(index))
                .or_else(|| {
                    source_vports
                        .iter()
                        .filter(|entry| Self::vport_contains_rect_center(entry, ll, ur))
                        .min_by(|left, right| {
                            let left_area = (left.upper_right.x - left.lower_left.x)
                                * (left.upper_right.y - left.lower_left.y);
                            let right_area = (right.upper_right.x - right.lower_left.x)
                                * (right.upper_right.y - right.lower_left.y);
                            left_area.total_cmp(&right_area)
                        })
                        .cloned()
                })
                .or_else(|| inherited_vport.clone())
                .unwrap_or_else(|| document::tables::VPort::new("*Active"));
            let cloned = inherited.is_none();
            if cloned {
                entry.handle = document::Handle::NULL;
            }
            entry.name = "*Active".to_string();
            self.apply_camera_to_vport(&mut entry, &tile.camera, ll, ur);
            entry.render_mode = tile.render_mode;
            // Each viewport persists its own grid display + grid-snap (#121).
            entry.grid_on = tile.grid_on;
            entry.snap_on = tile.snap_on;
            tile.spacing.store_in_vport(&mut entry, metric);
            if !entry.handle.is_valid() {
                entry.handle = self.session.document.allocate_handle();
            }
            if cloned && entry.sun_handle.is_valid() {
                let source_sun = self
                    .session.document
                    .objects
                    .get(&entry.sun_handle)
                    .and_then(|object| match object {
                        document::objects::ObjectType::ClassObject(value)
                            if matches!(
                                &value.data,
                                document::objects::ClassObjectData::Sun(_)
                            ) =>
                        {
                            Some(value.clone())
                        }
                        _ => None,
                    });
                if let Some(mut sun) = source_sun {
                    let handle = self.session.document.allocate_handle();
                    sun.handle = handle;
                    sun.owner = entry.handle;
                    sun.reactors.clear();
                    sun.xdictionary_handle = None;
                    self.session.document
                        .objects
                        .insert(handle, document::objects::ObjectType::ClassObject(sun));
                    entry.sun_handle = handle;
                    scene_objects_changed = true;
                }
            }
            let vport = entry.handle;
            self.session.document.vports.add_allow_duplicate(entry);
            tile.geo_map.store_in_viewport(&mut self.session.document, vport);
        }
        if scene_objects_changed {
            self.caches.object_data_cache = crate::entities::object_data::build_cache(&self.session.document);
            self.caches.lighting_cache.borrow_mut().clear();
        }
    }

    /// Mirror the live grid/snap toggles onto the active view's own store so the
    /// state stays independent per viewport: a model tile in model space, the
    /// layout's sheet viewport in paper space. (#121)
    pub fn set_active_tile_grid_snap(&mut self, grid_on: bool, snap_on: bool) {
        if self.session.current_layout != "Model" {
            // Paper space: target the active floating viewport if the user is
            // working inside one, otherwise the layout's sheet viewport. Each
            // viewport keeps its own grid/snap (round-tripped via status flags).
            let h = self
                .session.active_viewport
                .filter(|h| h.is_valid())
                .unwrap_or_else(|| self.current_layout_sheet_viewport_handle());
            if h.is_valid() {
                if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(h) {
                    vp.status.grid_on = grid_on;
                    vp.status.snap_on = snap_on;
                }
            }
            return;
        }
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        if let Some(t) = tiles.get_mut(active) {
            t.grid_on = grid_on;
            t.snap_on = snap_on;
        }
    }

    /// The active view's grid display + grid-snap, adopted into the live toggles
    /// on load and whenever the active viewport / tab / layout changes. Reads the
    /// model tile in model space, the sheet viewport in paper space. (#121)
    pub fn active_tile_grid_snap(&self) -> Option<(bool, bool)> {
        if self.session.current_layout != "Model" {
            let h = self
                .session.active_viewport
                .filter(|h| h.is_valid())
                .unwrap_or_else(|| self.current_layout_sheet_viewport_handle());
            if h.is_valid() {
                if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(h) {
                    return Some((vp.status.grid_on, vp.status.snap_on));
                }
            }
            return Some((false, false));
        }
        let tiles = self.view_state.model_tiles.borrow();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        tiles.get(active).map(|t| (t.grid_on, t.snap_on))
    }

    /// MEASUREMENT, which picks the default snap and grid spacing.
    pub(super) fn drawing_is_metric(&self) -> bool {
        self.session.document.header.measurement != 0
    }

    /// The layout viewport that keeps the live display settings in paper
    /// space: the one the user works in, else the layout's sheet viewport.
    fn paper_display_viewport_handle(&self) -> Handle {
        self.session
            .active_viewport
            .filter(|h| h.is_valid())
            .unwrap_or_else(|| self.current_layout_sheet_viewport_handle())
    }

    /// The active view's snap and grid spacing, from the same place as
    /// [`Self::active_tile_grid_snap`].
    pub fn active_view_spacing(&self) -> ViewSpacing {
        let metric = self.drawing_is_metric();
        if self.session.current_layout != "Model" {
            let handle = self.paper_display_viewport_handle();
            return match self.session.document.get_entity(handle) {
                Some(EntityType::Viewport(vp)) => ViewSpacing::of_viewport(vp, metric),
                _ => ViewSpacing::of_units(metric),
            };
        }
        let tiles = self.view_state.model_tiles.borrow();
        let active = self
            .view_state
            .active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        tiles
            .get(active)
            .map_or_else(|| ViewSpacing::of_units(metric), |tile| tile.spacing)
    }

    /// Keeps `spacing` in the active view. A save writes it to the file.
    pub fn set_active_view_spacing(&mut self, spacing: ViewSpacing) {
        let metric = self.drawing_is_metric();
        if self.session.current_layout != "Model" {
            let handle = self.paper_display_viewport_handle();
            if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) {
                spacing.store_in_viewport(vp, metric);
            }
            return;
        }
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        let active = self
            .view_state
            .active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        if let Some(tile) = tiles.get_mut(active) {
            tile.spacing = spacing;
        }
    }

    /// Set the paper-space camera from the sheet viewport's stored view.
    /// Returns true if a valid sheet viewport was found and the camera was set.
    ///
    /// The sheet viewport entity is the authoritative paper-space view (it
    /// round-trips through both the DXF and DWG writers). An older
    /// `OpenCADStudio_Camera_<layout>` named View is honoured only as a
    /// backward-compatible fallback for files saved under the previous scheme.
    fn apply_sheet_viewport_camera(&mut self) -> bool {
        // The Layout object already owns the authoritative sheet-viewport
        // handle. Do not scan every drawing entity on each Model↔Paper switch.
        let sheet_vp = match self
            .session.document
            .get_entity(self.current_layout_sheet_viewport_handle())
        {
            Some(EntityType::Viewport(vp)) => Some(vp.clone()),
            _ => None,
        };

        let vp = match sheet_vp {
            Some(v) if v.view_height.abs() >= 1e-9 => v,
            _ => {
                // Back-compat: files OCS saved with the named-View side-channel.
                let view_name = format!("OpenCADStudio_Camera_{}", self.session.current_layout);
                let fallback = self
                    .session.document
                    .views
                    .iter()
                    .find(|v| v.name == view_name)
                    .cloned();
                if let Some(view) = fallback {
                    return self.apply_camera_from_view_entry(&view, false);
                }
                return false;
            }
        };

        // Paper-space entities carry no world_offset → decode with a zero
        // offset, through the same shared decoder (twist included).
        let Some(cam) = self.camera_from_view_mode(
            vp.view_direction,
            vp.view_target,
            document::types::Vector2 {
                x: vp.view_center.x,
                y: vp.view_center.y,
            },
            vp.view_height,
            vp.twist_angle,
            vp.status.perspective,
            vp.lens_length,
        ) else {
            return false;
        };
        *self.view_state.camera.borrow_mut() = cam;
        self.epochs.camera_generation += 1;
        true
    }

    /// Write the current camera back into the document (VPort or sheet viewport)
    /// so it is saved with the file. Returns true if the document was modified.
    pub fn sync_camera_to_document(&mut self) -> bool {
        let cam = self.view_state.camera.borrow().clone();
        let view_dir = cam.rotation * glam::Vec3::Z;
        let view_height = cam.ortho_size() * 2.0;
        // Stored twist is the negative of the camera roll (the decoder applies
        // roll = -twist), so the saved view round-trips square.
        let twist = -cam.roll() as f64;
        let vd3 = stored_view_direction(view_dir);

        if self.session.current_layout == "Model" {
            self.with_own_views(Self::save_model_tiles_to_vports);
            true
        } else {
            let target_wcs = document::types::Vector3 {
                x: cam.target.x,
                y: cam.target.y,
                z: cam.target.z,
            };

            // The sheet viewport entity is the authoritative paper-space view;
            // it round-trips natively, so no named-View side-channel is needed.
            let sheet_handle = self.current_layout_sheet_viewport_handle();
            if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(sheet_handle) {
                // Paper-space position is stored in view_center (DCS).
                vp.view_center = document::types::Vector3::new(target_wcs.x, target_wcs.y, 0.0);
                vp.view_target = document::types::Vector3::ZERO;
                vp.view_direction = vd3;
                vp.view_height = view_height as f64;
                vp.twist_angle = twist;
                vp.status.perspective = cam.projection == view::camera::Projection::Perspective;
                vp.lens_length = cam.lens as f64;
            }
            true
        }
    }

    /// Restore the camera from the file's saved view (called once on open).
    /// Falls back to fit_all() if no saved view is available.
    pub fn restore_saved_camera(&mut self) {
        self.restore_saved_camera_inner(true);
    }

    /// Restore only camera/view state for automation's layout activation.
    /// Unlike an interactive first open, this never initializes a page setup,
    /// creates a viewport, or consumes the layout's unopened marker.
    pub fn restore_saved_camera_view_only(&mut self) {
        self.restore_saved_camera_inner(false);
    }

    fn restore_saved_camera_inner(&mut self, initialize_layout: bool) {
        let restored = if self.session.current_layout == "Model" {
            self.bring_views_back();
            // Tiled-layout restore takes precedence — it sets the camera too.
            // Single-tile files fall through to the *Active branch.
            self.restore_model_tiles_from_vports() || self.apply_active_vport_camera()
        } else {
            // Every paper layout has a full-screen sheet viewport that holds
            // its view; create one if a loaded file lacks it.
            let layout = self.session.current_layout.clone();
            // A layout opening for the first time, as the reference tells
            // it: its page setup was never initialized (a file's layout
            // with no paper), or it was created in this session and not
            // opened yet. Its page setup is initialized and, with
            // LAYOUTCREATEVIEWPORT, it gets its first viewport.
            if initialize_layout {
                let unopened = self.layout_setup.unopened_layouts.remove(&layout);
                let initialized = self.initialize_layout_page_setup(&layout);
                if unopened && !initialized {
                    self.fit_layout_sheet(&layout);
                }
                self.ensure_sheet_viewport(&layout);
                if unopened || initialized {
                    self.add_layout_default_viewport(&layout);
                }
            }
            self.apply_sheet_viewport_camera()
        };
        if restored {
            // The pose is the file's and must not move — but nothing has sized
            // its near/far, so `depth_half_range` stays unset and the
            // projection falls back to a guess scaled from the zoom distance.
            // On a drawing whose geometry reaches far off its plane that guess
            // is far too narrow and the geometry is silently clipped away.
            self.fit_depth_to_saved_extents();
        } else {
            self.fit_all();
        }
    }

    /// Zoom to the model when the file's view shows nothing of it and the file
    /// never recorded how far the model reaches: a program wrote that view
    /// without anybody looking through it. A script's DXF keeps the view at
    /// the origin with its objects on map coordinates, and opened empty.
    pub fn fit_a_view_nobody_looked_through(&mut self) {
        let header = &self.session.document.header;
        let (low, high) = (header.model_space_extents_min, header.model_space_extents_max);
        let was_measured = low.x < high.x || low.y < high.y;
        // A solid still being meshed is not in the measure below, and the view
        // may be on it.
        if was_measured
            || self.has_pending_meshes()
            || self.session.current_layout != "Model"
        {
            return;
        }
        let Some((min, max)) = self.model_space_extents_exact() else {
            return;
        };
        let shows_nothing = {
            /// Half the diagonal of the widest view, in half-heights.
            const WIDEST: f64 = 4.0;
            let camera = self.view_state.camera.borrow();
            let along = (camera.eye() - camera.target).normalize_or_zero();
            let away = (min + max) * 0.5 - camera.target;
            let aside = (away - along * away.dot(along)).length();
            aside > (max - min).length() * 0.5 + camera.ortho_size() as f64 * WIDEST
        };
        if shows_nothing {
            self.fit_all();
        }
    }

    /// Size the camera's near/far from the drawing's own recorded extent,
    /// leaving its pose alone. The recorded extent is that of the space the
    /// camera shows: model space's `$EXTMIN`/`$EXTMAX`, or the current
    /// layout's own extents. A sheet holds objects far off its plane (a
    /// legend or a block placed at Z = -6040) that the model's extent knows
    /// nothing about, and sizing a layout by the model clipped them away.
    ///
    /// `$EXTMIN`/`$EXTMAX` is untrustworthy for *positioning* — stale after an
    /// edit, or the 1e20 sentinel when the writer never computed it (see the
    /// `world_offset` selection notes) — which is why `fit_all` scans entities
    /// instead. It is the right input *here*: a near/far that is too wide only
    /// costs a little depth precision, while one that is too narrow deletes
    /// geometry outright, so erring on the drawing's own claim is the safe
    /// direction. It also costs nothing — no tessellation pass on open.
    fn fit_depth_to_saved_extents(&mut self) {
        // Same bound `model_space_extents`'s header fallback uses; rejects the
        // sentinel and any garbage that would blow the range up.
        const SANE_EXTENT: f64 = 1.0e16;
        let sane = |lo: document::types::Vector3, hi: document::types::Vector3| {
            (lo.x <= hi.x
                && lo.y <= hi.y
                && lo.z <= hi.z
                && [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() < SANE_EXTENT))
            .then(|| {
                (
                    glam::DVec3::new(lo.x, lo.y, lo.z),
                    glam::DVec3::new(hi.x, hi.y, hi.z),
                )
            })
        };
        let h = &self.session.document.header;
        let model = sane(h.model_space_extents_min, h.model_space_extents_max);
        // A layout that never recorded its extents (the sentinel, or an
        // empty box at the origin) keeps the model's as before.
        let extents = if self.session.current_layout == "Model" {
            model
        } else {
            sane(h.paper_space_extents_min, h.paper_space_extents_max)
                .filter(|(min, max)| min.x < max.x || min.y < max.y)
                .or(model)
        };
        if let Some((min, max)) = extents {
            self.view_state.camera.borrow_mut().fit_depth_to_bounds_f64(min, max);
        }
    }

    fn fit_paper_space_extents(&mut self) {
        let layout_block = self.current_layout_block_handle();
        let mut min = glam::DVec3::splat(f64::INFINITY);
        let mut max = glam::DVec3::splat(f64::NEG_INFINITY);
        {
            let mut include = |x: f64, y: f64, z: f64| {
                const SANE_EXTENT: f64 = 1.0e16;
                if x.is_finite()
                    && y.is_finite()
                    && z.is_finite()
                    && x.abs() < SANE_EXTENT
                    && y.abs() < SANE_EXTENT
                    && z.abs() < SANE_EXTENT
                {
                    let point = glam::DVec3::new(x, y, z);
                    min = min.min(point);
                    max = max.max(point);
                }
            };

            // The physical sheet is always part of Paper Space extents, even
            // when the layout contains no entities (#539).
            if let Some(((x0, y0), (x1, y1))) = self.paper_limits() {
                include(x0, y0, 0.0);
                include(x1, y1, 0.0);
            }

            // Paper entities and viewport borders belong to the sheet. Model
            // content projected through those viewports deliberately does not.
            let scale = if self.session.current_layout == "Model" {
                crate::scene::annotative::scale_handle_by_name(
                    &self.session.document,
                    &self.session.document.header.current_annotation_scale,
                )
            } else {
                self.session.paper_annotation_scale_handle()
            };
            for wire in self.wires_for_block_culled(
                layout_block,
                None,
                None,
                None,
                None,
                scale,
                self.annotation_all_visible(),
                None,
                None,
            ) {
                let is_infinite = Self::handle_from_wire_name(&wire.name)
                    .and_then(|handle| self.session.document.get_entity(handle))
                    .is_some_and(|entity| {
                        matches!(entity, EntityType::XLine(_) | EntityType::Ray(_))
                    });
                if is_infinite {
                    for &[x, y, z] in &wire.key_vertices {
                        include(x, y, z);
                    }
                } else {
                    for (index, &[x, y, z]) in wire.points.iter().enumerate() {
                        let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
                        include(
                            x as f64 + low[0] as f64,
                            y as f64 + low[1] as f64,
                            z as f64 + low[2] as f64,
                        );
                    }
                }
            }

            // Hatches, wipeouts and raster images are GPU-only and may carry
            // no normal wire outline, so include their visible paper bounds.
            let (hatches, wipeouts, images) = self.paper_sheet_render_models();
            // At the height each one is drawn at, as the model's extents.
            for hatch in hatches.iter().chain(wipeouts.iter()) {
                for [x, y, z] in hatch.world_outline() {
                    include(hatch.world_origin[0] + x, hatch.world_origin[1] + y, z);
                }
            }
            for image in images.iter() {
                for (corner, low) in image.corners.iter().zip(image.corners_low.iter()) {
                    include(
                        corner[0] as f64 + low[0] as f64,
                        corner[1] as f64 + low[1] as f64,
                        corner[2] as f64 + low[2] as f64,
                    );
                }
            }
        }

        if !min.is_finite() || !max.is_finite() {
            return;
        }
        if min == max {
            max += glam::DVec3::splat(1.0);
        }
        self.view_state.camera.borrow_mut().fit_to_bounds_bordered(
            min,
            max,
            self.view_state.last_render_aspect.get().max(0.01),
            self.active_camera_pixels(),
        );
        self.epochs.camera_generation += 1;
    }

    /// Absolute-WCS bounds of everything visible in `block` — the one extents
    /// walk behind ZOOM EXTENTS and the drawing-extents readers.
    ///
    /// Nothing is rejected here on a guess. An earlier version dropped any wire
    /// whose centroid fell outside the inter-quartile consensus of the others,
    /// to stop one junk wire from a bad parse poisoning the box. It also
    /// dropped legitimately remote geometry — an outlying detail, a survey
    /// point, a block placed far from the rest — so ZOOM EXTENTS quietly
    /// refused to reach it. `SANE_EXTENT` and the finite test are the only
    /// filters now; the ±1e6 display segments that motivated the old heuristic
    /// come from XLine / Ray, which are handled explicitly below.
    pub fn visible_block_bounds(&self, block: Handle) -> Option<(glam::DVec3, glam::DVec3)> {
        self.visible_block_bounds_with(block, true).flatten()
    }

    /// [`Scene::visible_block_bounds`]; with `allow_build` false model space
    /// is measured from an up-to-date resident set only, never a new
    /// tessellation, and `None` says there is none yet.
    pub(super) fn visible_block_bounds_with(
        &self,
        block: Handle,
        allow_build: bool,
    ) -> Option<Option<(glam::DVec3, glam::DVec3)>> {
        self.visible_block_bounds_opts(block, allow_build, allow_build, &HiddenClouds::default())
    }

    /// [`Scene::visible_block_bounds`] as a view that hides the `concealed`
    /// point clouds shows it: Zoom Extents does not reach for a cloud the
    /// user cannot see.
    pub(super) fn block_bounds_in_view(
        &self,
        block: Handle,
        concealed: &HiddenClouds,
    ) -> Option<(glam::DVec3, glam::DVec3)> {
        self.visible_block_bounds_opts(block, true, true, concealed).flatten()
    }

    /// The model's extents as a save stamps them: measured from a resident
    /// set already up to date where there is one (a sheet's viewports keep
    /// one), so saving from a sheet does not tessellate the whole model again
    /// (~400 ms on every autosave of a large drawing).
    pub fn model_extents_for_save(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        let model = self.model_space_block_handle();
        self.visible_block_bounds_opts(model, false, true, &HiddenClouds::default())
            .flatten()
            .or_else(|| self.visible_block_bounds(model))
    }

    fn visible_block_bounds_opts(
        &self,
        block: Handle,
        allow_build: bool,
        measure_nonwire: bool,
        concealed: &HiddenClouds,
    ) -> Option<Option<(glam::DVec3, glam::DVec3)>> {
        if block.is_null() {
            return Some(None);
        }
        let mut bounds: Option<(glam::DVec3, glam::DVec3)> = None;
        macro_rules! fold {
            ($pair:expr) => {
                fold_sane_bounds(&mut bounds, $pair)
            };
        }

        // Drawing extents must not depend on where the camera happens to be
        // looking: the result is cached per geometry epoch, and a floating
        // viewport's own camera is derived FROM the extents
        // (`camera_for_viewport`), so reading the camera here recurses. A wire
        // with no precise position falls back to the z = 0 plane.
        // Authoring graphics belong to the editor view, never INSERT geometry.
        // Include them when framing/reopening an edited definition, even if
        // the block contains parameters only.
        if self.block_edit.block_edit_block == Some(block) {
            for (_, parameter) in super::block_point_parameter::parameters(&self.session.document, block) {
                for point in [
                    parameter.parameter.definition_point,
                    parameter.definition_label_point,
                ] {
                    let point = glam::DVec3::new(point.x, point.y, point.z);
                    fold!(Some((point, point)));
                }
            }
            for parameter in super::block_distance_parameter::parameters(&self.session.document, block) {
                let graphic = super::block_distance_parameter::graphic(&parameter);
                for point in graphic.lines.into_iter().flatten().chain([
                    parameter.native.definition_base_point,
                    parameter.native.definition_end_point,
                ]) {
                    let point = glam::DVec3::new(point.x, point.y, point.z);
                    fold!(Some((point, point)));
                }
            }
            for parameter in super::block_orientation_parameter::parameters(&self.session.document, block) {
                let graphic = super::block_orientation_parameter::graphic(&parameter);
                for point in graphic
                    .lines
                    .into_iter()
                    .flatten()
                    .chain(graphic.labels.into_iter().map(|(p, _)| p))
                    .chain([
                        parameter.native.definition_base_point,
                        parameter.native.definition_end_point,
                    ])
                {
                    let point = glam::DVec3::new(point.x, point.y, point.z);
                    fold!(Some((point, point)));
                }
            }
            let locations = super::block_basepoint::parameter(&self.session.document, block)
                .map(|(_, p)| p.parameter.definition_point)
                .into_iter()
                .chain(
                    super::block_lookup::parameters(&self.session.document, block)
                        .into_iter()
                        .map(|(_, p)| p.parameter.definition_point),
                )
                .chain(
                    super::block_actions::actions(&self.session.document, block)
                        .into_iter()
                        .flat_map(|(handle, a, _, _)| {
                            std::iter::once(a.display_location)
                                .chain(super::block_actions::frame_outline(&self.session.document, handle))
                        }),
                );
            for point in locations {
                let point = glam::DVec3::new(point.x, point.y, point.z);
                fold!(Some((point, point)));
            }
            if let Some(parameter) = super::block_visibility::parameter(&self.session.document, block) {
                let point = parameter.def_point;
                let point = glam::DVec3::new(point.x, point.y, point.z);
                fold!(Some((point, point)));
            }
        }
        let bounds_started = crate::perf::enabled().then(iced::time::Instant::now);
        // The current layout's sheet draws its annotative objects at the scale
        // it stores; they are measured as drawn.
        let scale = if block != self.model_space_block_handle()
            && block == self.current_layout_block_handle()
            && self.session.current_layout != "Model"
        {
            self.session.paper_annotation_scale_handle()
        } else {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        };
        // The resident set is the full, un-culled, LOD-free tessellation the
        // block actually renders from. Culled input would fit only what is
        // already on screen, so each ZOOM EXTENTS would zoom out a little and
        // reveal more, converging on the true extent after several uses (#51).
        // Infinite display segments do not contribute to drawing extents;
        // their base points are a fallback for otherwise empty drawings.
        let (wire_bounds, infinite_base) = if block == self.model_space_block_handle() {
            self.model_wire_bounds(block, scale, allow_build, concealed)?
        } else {
            let wires = self.resident_wires_for(&self.view_spec(block, None, scale, None, None));
            let mut extents = WireExtents::default();
            extents.add_wires(&self.session.document, None, &wires.wires, &mut StubBounds::new());
            extents.add_points(&wires.points);
            extents.total(concealed)
        };
        fold!(wire_bounds);

        let wires_ms = crate::perf::elapsed_ms(bounds_started);
        // Meshes, rasters and fills, measured apart from the wires. For model
        // space they are kept until a mesh, image, fill or block reference
        // changes: walking every reference for its solids cost 65 ms on each
        // new viewport (each fits itself to the model) and each layout open.
        let wire_part = bounds.take();
        let model_space = block == self.model_space_block_handle();
        let kept = model_space.then(|| self.kept_model_nonwire_bounds()).flatten();
        // Off the model view (on a sheet), measuring them builds every fill
        // and walks every reference for its solids, ~140 ms, for extents that
        // only frame grids and depth there. Those callers keep the previous
        // extents instead; ZOOM EXTENTS and fitting (`allow_build`) measure.
        if kept.is_none()
            && model_space
            && !measure_nonwire
            && block != self.content_render_block_handle()
            && self.caches.model_extents_cache.borrow().is_some()
        {
            return None;
        }
        if let Some(kept) = kept {
            bounds = kept;
        } else {
            // 3D solids render as meshes, not wires: a drawing of only solids has
            // no wire to fit.
            for (&handle, set) in &self.models.meshes {
                let Some(entity) = self.session.document.get_entity(handle) else {
                    continue;
                };
                if !self.mesh_entity_visible(handle)
                    || self.ole_hidden(entity)
                    || !self.belongs_to_visible_block(handle, entity.common().owner_handle, block)
                {
                    continue;
                }
                let [x0, y0, x1, y1] = set.world_aabb;
                let [z0, z1] = set.z_aabb;
                let lo = glam::DVec3::new(x0 as f64, y0 as f64, z0 as f64);
                let hi = glam::DVec3::new(x1 as f64, y1 as f64, z1 as f64);
                if lo.is_finite() && hi.is_finite() {
                    fold!(Some((lo.min(hi), lo.max(hi))));
                }
            }
            // Solids inside blocks draw as one mesh instance per insert, placed
            // where the insert puts them: that is the content the skipped insert
            // marker stands for.
            // The block on screen reads the placements from the render's own
            // mesh list, kept across edits, instead of walking every
            // reference for them again (60 ms on a large sheet set).
            let placed = if block == self.content_render_block_handle() {
                self.meshes_arc()
            } else {
                mesh_list(self.instanced_block_meshes(
                    block,
                    None,
                    scale,
                    self.annotation_all_visible(),
                    None,
                    None,
                    None,
                ))
            };
            for set in placed.iter() {
                if let Some([x0, y0, z0, x1, y1, z1]) = set.instance_aabb {
                    fold!(Some((
                        glam::DVec3::new(x0, y0, z0),
                        glam::DVec3::new(x1, y1, z1)
                    )));
                }
            }

            // Raster images, OLE frames and underlays draw as GPU quads; with
            // their frames hidden they carry no wire outline at all.
            for (&handle, image) in &self.models.images {
                let Some(entity) = self.session.document.get_entity(handle) else {
                    continue;
                };
                if !self.mesh_entity_visible(handle)
                    || !self.belongs_to_visible_block(handle, entity.common().owner_handle, block)
                {
                    continue;
                }
                for (corner, low) in image.corners.iter().zip(image.corners_low.iter()) {
                    let point = glam::DVec3::new(
                        corner[0] as f64 + low[0] as f64,
                        corner[1] as f64 + low[1] as f64,
                        corner[2] as f64 + low[2] as f64,
                    );
                    if point.is_finite() {
                        fold!(Some((point, point)));
                    }
                }
            }

            // HATCH tessellates to no wires at all (#131), so a drawing whose
            // outermost geometry is a fill — or which is nothing but fills — has
            // to pick its bounds up from the fill models themselves. The paper
            // sheet already does this; model space did not.
            // The renderer already holds the fill models for the block it is
            // drawing, keyed by geometry epoch — reuse that rather than exploding
            // every INSERT again on each ZOOM EXTENTS. Only a block that is not
            // the one on screen (model space while a BEDIT is open) has to build
            // its own set.
            let hatches = if block == self.content_render_block_handle() {
                // Selection tint is a separate live overlay, and colour does not
                // affect extents. Reuse the same stable resident cache as rendering.
                self.hatch_models_arc_for_view(false)
            } else {
                std::sync::Arc::new(self.synced_hatch_models(&self.view_spec(block, None, scale, None, None), false))
            };
            // Each fill is measured where it is drawn: at its elevation, or
            // in its own plane, not on Z = 0. The depth a viewport and ZOOM
            // EXTENTS size from these extents left out a fill far below the
            // rest of the model, and it was not drawn.
            for hatch in hatches.iter() {
                for [x, y, z] in hatch.world_outline() {
                    // NaN separators between disconnected paths fall out on
                    // the finite test — they must not be treated as vertices.
                    let point = glam::DVec3::new(hatch.world_origin[0] + x, hatch.world_origin[1] + y, z);
                    if point.is_finite() {
                        fold!(Some((point, point)));
                    }
                }
            }
            if model_space {
                *self.caches.model_nonwire_bounds.borrow_mut() =
                    Some((self.epochs.geometry_epoch, bounds));
            }
        }
        let nonwire = bounds;
        bounds = wire_part;
        fold!(nonwire);

        let hatches_ms = crate::perf::elapsed_ms(bounds_started);
        // Drawing holds only infinite construction geometry: fall back to its
        // base points rather than reporting nothing.
        if bounds.is_none() {
            for point in infinite_base {
                fold!(Some((point, point)));
            }
        }
        if hatches_ms >= 5.0 {
            crate::perf_record!(
                "[perf] block-bounds wires={wires_ms:.1}ms total={hatches_ms:.1}ms allow_build={allow_build}"
            );
        }
        Some(bounds)
    }

    /// Wire bounds of model space, kept per entity and patched from the
    /// geometry journal: an edit refolds the entities it touched instead of
    /// every wire of the drawing. Measured from the set ZOOM EXTENTS asks
    /// for when `allow_build`, else from any up-to-date unfiltered set of the
    /// block (a paper viewport's); `None` when there is no such set.
    fn model_wire_bounds(
        &self,
        block: Handle,
        scale: Option<Handle>,
        allow_build: bool,
        concealed: &HiddenClouds,
    ) -> Option<(Option<(glam::DVec3, glam::DVec3)>, Vec<glam::DVec3>)> {
        // An edit naming more entities than this refolds the whole set.
        const PATCH_LIMIT: usize = 16_384;
        let epoch = self.epochs.geometry_epoch;
        if let Some(cached) = self.caches.model_wire_extents.borrow().as_ref() {
            if cached.epoch == epoch {
                return Some(cached.total(concealed));
            }
        }
        let built = allow_build.then(|| self.resident_wires_for(&self.view_spec(block, None, scale, None, None)));
        let sets = self.tessellation.resident_wire_sets.borrow();
        let set = match &built {
            Some(built) => sets.values().find(|set| Arc::ptr_eq(&set.wires, &built.wires)),
            None => sets
                .values()
                .filter(|set| set.block == block && set.unfiltered && set.epoch == epoch)
                .max_by_key(|set| set.used.get()),
        };
        let (wires, points, layout) = match (set, &built) {
            (Some(set), _) => (&set.wires, &set.points, set.layout.as_ref()),
            (None, Some(built)) => (&built.wires, &built.points, None),
            (None, None) => return None,
        };
        let mut cache = self.caches.model_wire_extents.borrow_mut();
        let mut stub_bounds = StubBounds::new();
        let patched = match (cache.as_mut(), layout) {
            (Some(extents), Some(layout)) => match self.replay_since(extents.epoch) {
                Some(changes) if changes.len() <= PATCH_LIMIT => {
                    for (handle, _) in &changes {
                        extents.per_handle.remove(handle);
                        extents.infinite.remove(handle);
                        if let Some(&(start, len)) = layout.ranges.get(handle) {
                            let (start, len) = (start as usize, len as usize);
                            extents.add_wires(
                                &self.session.document,
                                Some(*handle),
                                &wires[start..start + len],
                                &mut stub_bounds,
                            );
                        }
                    }
                    extents.loose = None;
                    extents.add_wires(
                        &self.session.document,
                        None,
                        &wires[layout.marker_start.min(wires.len())..],
                        &mut stub_bounds,
                    );
                    extents.epoch = epoch;
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if !patched {
            let mut fresh = WireExtents { epoch, ..WireExtents::default() };
            let document = &self.session.document;
            match layout {
                Some(layout) => {
                    // Measured in parallel chunks, each with its own stub
                    // memo: the first measure of a 100k-entity model (on the
                    // first frame of a layout) took 200 ms on one thread.
                    use crate::par::prelude::*;
                    let runs: Vec<(Handle, (u32, u32))> =
                        layout.ranges.iter().map(|(handle, &range)| (handle, range)).collect();
                    let parts: Vec<WireExtents> = runs
                        .par_chunks(2048)
                        .map(|chunk| {
                            let mut part = WireExtents::default();
                            let mut stubs = StubBounds::new();
                            for &(handle, (start, len)) in chunk {
                                part.add_wires(
                                    document,
                                    Some(handle),
                                    &wires[start as usize..start as usize + len as usize],
                                    &mut stubs,
                                );
                            }
                            part
                        })
                        .collect();
                    for part in parts {
                        fresh.per_handle.extend(part.per_handle);
                        fresh.infinite.extend(part.infinite);
                    }
                    fresh.add_wires(
                        document,
                        None,
                        &wires[layout.marker_start.min(wires.len())..],
                        &mut stub_bounds,
                    );
                }
                None => fresh.add_wires(document, None, wires, &mut stub_bounds),
            }
            *cache = Some(fresh);
        }
        if let Some(extents) = cache.as_mut() {
            extents.add_points(points);
        }
        cache.as_ref().map(|extents| extents.total(concealed))
    }

    /// [`Self::block_bounds_in_view`], of what the view worked in shows of it
    /// where that does not look straight down.
    pub(super) fn bounds_shown(&self, block: Handle, concealed: &HiddenClouds) -> Option<(glam::DVec3, glam::DVec3)> {
        // First: the other reads what this one measures.
        let plan = self.block_bounds_in_view(block, concealed);
        self.off_plan_bounds(block, concealed).or(plan)
    }

    /// The bounds of model space last measured, without `handles` and the
    /// `concealed` point clouds.
    pub(super) fn plan_bounds_without(
        &self,
        handles: &HashSet<Handle>,
        concealed: &HiddenClouds,
    ) -> Option<(glam::DVec3, glam::DVec3)> {
        let mut bounds = self.kept_model_nonwire_bounds().flatten();
        if let Some(extents) = self.caches.model_wire_extents.borrow().as_ref() {
            fold_sane_bounds(&mut bounds, extents.loose);
            fold_sane_bounds(&mut bounds, extents.points.1);
            let shown = |handle: &Handle| !handles.contains(handle) && !concealed.contains(handle);
            for (_, &pair) in extents.per_handle.iter().filter(|(handle, _)| shown(handle)) {
                fold_sane_bounds(&mut bounds, Some(pair));
            }
        }
        bounds
    }

    /// Model space's non-wire bounds, while no mesh, raster, fill or block
    /// reference changed since they were measured.
    fn kept_model_nonwire_bounds(&self) -> Option<Option<(glam::DVec3, glam::DVec3)>> {
        let (epoch, bounds) = (*self.caches.model_nonwire_bounds.borrow())?;
        let valid = self.category_cache_valid(
            epoch,
            CACHE_CATEGORY_MESH | CACHE_CATEGORY_IMAGE | CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INSERT_HATCH,
            |handle| {
                self.models.meshes.contains_key(&handle)
                    || self.models.images.contains_key(&handle)
                    || self.models.hatches.contains_key(&handle)
                    || matches!(self.session.document.get_entity(handle), Some(EntityType::Insert(_)))
            },
        );
        if !valid {
            return None;
        }
        if let Some((kept, _)) = self.caches.model_nonwire_bounds.borrow_mut().as_mut() {
            *kept = self.epochs.geometry_epoch;
        }
        Some(bounds)
    }

    pub fn fit_all(&mut self) {
        if self.session.active_viewport.is_some() {
            if let Some((mut min, mut max)) = self.model_space_extents_exact() {
                if min == max {
                    max += glam::DVec3::splat(1.0);
                    min -= glam::DVec3::splat(1.0);
                }
                self.fit_active_viewport_to_bounds(min, max);
            }
            return;
        }
        if self.session.current_layout != "Model" {
            self.fit_paper_space_extents();
            return;
        }

        let Some((min, mut max)) = self.bounds_of_current_view(self.current_layout_block_handle()) else {
            // Nothing usable to fit: leave the camera where it is.
            return;
        };
        if min == max {
            max += glam::DVec3::splat(1.0);
        }
        let (min, max) = self.uncovered(min, max);
        let aspect = self.active_camera_aspect();
        // f64 all the way into the camera: a UTM-scale drawing loses whole
        // metres to an f32 round-trip, which shows up as a fit that sits
        // slightly off the geometry it was asked to frame.
        let pixels = self.active_camera_pixels();
        self.view_state.camera
            .borrow_mut()
            .fit_to_bounds_bordered(min, max, aspect, pixels);
        self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        self.epochs.camera_generation += 1;
    }

    /// World units per screen pixel of the model view as the camera stands
    /// now (not as last drawn).
    pub fn camera_world_per_pixel(&self) -> Option<f64> {
        let (_, h) = self.active_camera_pixels()?;
        (h > 0.0).then(|| 2.0 * f64::from(self.view_state.camera.borrow().ortho_size()) / f64::from(h))
    }

    /// Fits the view to the world box `min`..`max` (as ZOOM Extents frames
    /// the drawing).
    pub fn fit_box(&mut self, min: glam::DVec3, mut max: glam::DVec3) {
        if min == max {
            max += glam::DVec3::splat(1.0);
        }
        let (min, max) = self.uncovered(min, max);
        let aspect = self.active_camera_aspect();
        let pixels = self.active_camera_pixels();
        self.view_state.camera.borrow_mut().fit_to_bounds_bordered(min, max, aspect, pixels);
        self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        self.epochs.camera_generation += 1;
    }

    /// Fit model space while including transient locations that affect the
    /// current interaction but are not part of rendered entity geometry.
    pub fn fit_all_with_extra_points(&mut self, points: &[glam::DVec3]) {
        if self.session.active_viewport.is_some() || self.session.current_layout != "Model" {
            self.fit_all();
            return;
        }
        let mut bounds = self.bounds_of_current_view(self.current_layout_block_handle());
        for point in points.iter().copied().filter(|point| point.is_finite()) {
            bounds = Some(match bounds {
                Some((min, max)) => (min.min(point), max.max(point)),
                None => (point, point),
            });
        }
        let Some((min, mut max)) = bounds else {
            return;
        };
        if min == max {
            max += glam::DVec3::splat(1.0);
        }
        let aspect = self.active_camera_aspect();
        let pixels = self.active_camera_pixels();
        self.view_state.camera
            .borrow_mut()
            .fit_to_bounds_bordered(min, max, aspect, pixels);
        self.epochs.projection_bounds_epoch.set(self.epochs.geometry_epoch);
        self.epochs.camera_generation += 1;
    }

    /// Fit every tiled Model viewport independently. The drawing bounds are
    /// shared, but each tile keeps its own orientation and uses its own screen
    /// aspect when calculating the required zoom.
    pub fn fit_all_model_viewports(&mut self) {
        if self.session.current_layout != "Model" || self.view_state.model_tiles.borrow().len() <= 1 {
            self.fit_all();
            return;
        }
        let generation_before = self.epochs.camera_generation;
        self.fit_all();
        if self.epochs.camera_generation == generation_before {
            return;
        }
        let Some((min, max)) = self.view_state.camera.borrow().fitted_model_bounds() else {
            return;
        };
        // A view that hides other point clouds than the current one, or shows
        // one somewhere else, has extents of its own.
        let current = self.hidden_clouds();
        let own: Vec<Option<(glam::DVec3, glam::DVec3)>> = (0..self.view_state.model_tiles.borrow().len())
            .map(|tile| {
                let hidden = self.hidden_clouds_of(tile);
                (hidden != current || !self.cloud_look_of(tile).moved.is_empty())
                    .then(|| self.bounds_of_view(self.current_layout_block_handle(), tile))
                    .flatten()
            })
            .collect();

        let (canvas_w, canvas_h) = self.selection.borrow().view.vp_size;
        let fallback = self.view_state.last_render_aspect.get().max(0.01);
        let aspects: Vec<f32> = self
            .view_state.model_tiles
            .borrow()
            .iter()
            .map(|tile| {
                let width = tile.rect.width * canvas_w;
                let height = tile.rect.height * canvas_h;
                if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                    width / height
                } else {
                    fallback
                }
            })
            .collect();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(aspects.len().saturating_sub(1));
        let live_camera = self.view_state.camera.borrow_mut();
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        for (index, tile) in tiles.iter_mut().enumerate() {
            let aspect = aspects.get(index).copied().unwrap_or(fallback);
            if index == active {
                tile.camera = live_camera.clone();
            } else {
                let pixels = (tile.rect.width * canvas_w, tile.rect.height * canvas_h);
                let pixels = (pixels.0 > 0.0 && pixels.1 > 0.0).then_some(pixels);
                let (min, max) = own.get(index).copied().flatten().unwrap_or((min, max));
                let max = if min == max { max + glam::DVec3::ONE } else { max };
                tile.camera.fit_to_bounds_bordered(min, max, aspect, pixels);
            }
        }
        if let Some(aspect) = aspects.get(active) {
            self.view_state.last_render_aspect.set(*aspect);
        }
        self.epochs.camera_generation += 1;
    }

    pub fn update(&mut self, _dt: Duration) {
        // The glyph atlas grew or re-baked since this scene last built its
        // caches (a CJK sheet set bakes thousands of tiles on first sight):
        // every quad laid out before that samples the wrong tile — scrambled
        // text in the affected blocks / viewports. One structural bump
        // re-lays-out all text against the settled atlas.
        let atlas_gen = crate::scene::text::sdf_atlas::generation();
        if self.tessellation.last_atlas_generation.get() != atlas_gen {
            self.tessellation.last_atlas_generation.set(atlas_gen);
            self.bump_geometry();
        }
    }
}

/// The drawing's ACAD_BACKGROUND dictionary, made when it has none.
fn background_dictionary(document: &mut document::Document) -> Option<Handle> {
    use document::objects::{Dictionary, ObjectType};
    let root = document.header.named_objects_dict_handle;
    let Some(ObjectType::Dictionary(root_dictionary)) = document.objects.get(&root) else {
        return None;
    };
    if let Some(existing) = root_dictionary.get("ACAD_BACKGROUND") {
        if matches!(
            document.objects.get(&existing),
            Some(ObjectType::Dictionary(_))
        ) {
            return Some(existing);
        }
    }
    let handle = document.allocate_handle();
    let mut dictionary = Dictionary::new();
    dictionary.handle = handle;
    dictionary.owner = root;
    dictionary.reactors.push(root);
    document
        .objects
        .insert(handle, ObjectType::Dictionary(dictionary));
    if let Some(ObjectType::Dictionary(root_dictionary)) = document.objects.get_mut(&root) {
        root_dictionary.add_entry("ACAD_BACKGROUND", handle);
    }
    Some(handle)
}

/// A new background object in ACAD_BACKGROUND, keyed by its own handle as
/// the reference keys it. Null when the drawing has no named-objects root.
pub fn add_background(
    document: &mut document::Document,
    data: document::objects::ClassObjectData,
) -> Handle {
    use document::objects::{ClassObject, ObjectType};
    let Some(dictionary) = background_dictionary(document) else {
        return Handle::NULL;
    };
    let handle = document.allocate_handle();
    let mut object = ClassObject::new(data);
    object.handle = handle;
    object.owner = dictionary;
    object.reactors = vec![dictionary];
    document
        .objects
        .insert(handle, ObjectType::ClassObject(object));
    if let Some(ObjectType::Dictionary(entries)) = document.objects.get_mut(&dictionary) {
        entries.add_entry(format!("{:X}", handle.value()), handle);
    }
    handle
}

/// Erases a background object once no view or viewport refers to it (the
/// reference erases a view's background when it is replaced, cleared or the
/// view deleted, and a viewport's when the viewport takes another).
pub fn erase_background(document: &mut document::Document, handle: Handle) {
    use document::objects::{ClassObjectData as D, ObjectType};
    if !handle.is_valid()
        || document.views.iter().any(|view| view.background_handle == handle)
        || document.vports.iter().any(|vport| vport.background_handle == handle)
        || document.entities().any(|entity| {
            matches!(entity, document::EntityType::Viewport(viewport) if viewport.background_handle == handle)
        })
    {
        return;
    }
    let owner = match document.objects.get(&handle) {
        Some(ObjectType::ClassObject(object))
            if matches!(
                object.data,
                D::SolidBackground(_)
                    | D::GradientBackground(_)
                    | D::ImageBackground(_)
                    | D::GroundPlaneBackground(_)
                    | D::SkyLightBackground(_)
                    | D::IblBackground(_)
            ) =>
        {
            object.owner
        }
        _ => return,
    };
    document.objects.remove(&handle);
    if let Some(ObjectType::Dictionary(entries)) = document.objects.get_mut(&owner) {
        entries.entries.retain(|(_, entry)| *entry != handle);
    }
}

/// A copy of a background object (the reference gives each view and
/// viewport its own); null for none.
pub fn copy_background(document: &mut document::Document, handle: Handle) -> Handle {
    use document::objects::{ClassObjectData as D, ObjectType};
    match document.objects.get(&handle) {
        Some(ObjectType::ClassObject(object))
            if matches!(
                object.data,
                D::SolidBackground(_)
                    | D::GradientBackground(_)
                    | D::ImageBackground(_)
                    | D::GroundPlaneBackground(_)
                    | D::SkyLightBackground(_)
                    | D::IblBackground(_)
            ) =>
        {
            let data = object.data.clone();
            add_background(document, data)
        }
        _ => Handle::NULL,
    }
}

#[cfg(test)]
#[path = "zoom_object_tests.rs"]
mod zoom_object_tests;

#[cfg(test)]
mod far_view_center_tests {
    use super::*;

    #[test]
    fn far_view_center_lands_where_the_view_was_saved() {
        // A twisted viewport whose target was saved far from the drawing:
        // its view_center (a DCS offset from that target) is ~5e8 long. The
        // camera has to land on the drawing to the millimetre; folding the
        // offset through f32 axes put it tens of units off.
        let target = document::types::Vector3::new(34_000_000.0, 630_000_000.0, 0.0);
        let twist: f64 = -0.93;
        let want = glam::DVec2::new(500_000.0, 4_000_000.0);
        // WCS = target + R(-twist) * center, so center = R(twist) * (want - target).
        let d = want - glam::DVec2::new(target.x, target.y);
        let (s, c) = twist.sin_cos();
        let center = document::types::Vector2::new(c * d.x - s * d.y, s * d.x + c * d.y);
        assert!(center.x.hypot(center.y) > 4.0e8);

        let scene = crate::scene::Scene::new();
        let cam = scene
            .camera_from_view_mode(
                document::types::Vector3::new(0.0, 0.0, 1.0),
                target,
                center,
                100.0,
                twist,
                false,
                50.0,
            )
            .expect("a camera");
        assert!(
            (cam.target.x - want.x).abs() < 1e-3 && (cam.target.y - want.y).abs() < 1e-3,
            "camera at {:?}, view saved at {want:?}",
            cam.target
        );
    }
}

/// How Find and Replace brings a match into view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FindZoom {
    /// Keep the zoom, centre on the match.
    Center,
    /// Zoom to a text of this height.
    TextHeight(f64),
    /// Zoom to an object that has no text height.
    Object,
}

/// The view direction as it is written to a VPORT or VIEWPORT. The camera
/// rotation is f32, so a plan view read as `0,0,1` comes back as
/// `0,-1.19e-7,1`; a reader then sees a tilted "custom" view instead of a
/// plan one. Components the reader treats as zero (the `1e-6` used when the
/// camera is built) are written as exact zeros.
fn stored_view_direction(view_dir: glam::Vec3) -> document::types::Vector3 {
    let snap = |c: f32| if c.abs() < 1e-6 { 0.0 } else { c as f64 };
    let d = glam::DVec3::new(snap(view_dir.x), snap(view_dir.y), snap(view_dir.z))
        .normalize_or(glam::DVec3::Z);
    document::types::Vector3 { x: d.x, y: d.y, z: d.z }
}
