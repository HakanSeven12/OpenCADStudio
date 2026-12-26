//! Objects that look different from above than from elsewhere: a plan shows
//! the lines of walls, pipes or surfaces their styles have for it, every
//! other view the lines and bodies of the model.

use super::*;
use crate::entities::{arch, civil};

/// The wires of a view that does not look straight down.
pub(super) struct OffPlanWires {
    epoch: u64,
    /// The content id of the wires they were made from, and their own.
    base: u64,
    gen: u64,
    pub(super) bytes: usize,
    set: WireSet,
}

/// The sets kept: a few views draw at a time.
const KEPT: usize = 8;

/// Whether `entity` itself looks different off the plan.
pub(super) fn looks_different(document: &Document, entity: &EntityType) -> bool {
    let EntityType::Extended(extended) = entity else { return false };
    match &extended.data {
        document::entities::ExtendedEntityData::Civil(data) => civil::has_model(data),
        document::entities::ExtendedEntityData::Arch(_) | document::entities::ExtendedEntityData::Aec(_) => {
            arch::has_body(entity, document)
        }
        _ => false,
    }
}

/// Until it goes, objects tessellate as they look off the plan.
struct Back<'a>(&'a std::cell::Cell<bool>);

impl Drop for Back<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl Scene {
    fn draw_off_plan(&self) -> Back<'_> {
        self.tessellation.off_plan.set(true);
        Back(&self.tessellation.off_plan)
    }

    /// Whether the view worked in does not look straight down.
    fn works_off_plan(&self) -> bool {
        let angled = |camera: &view::camera::Camera| Self::plan_rect_of(camera, 1.0).is_none();
        match self.session.active_viewport {
            Some(viewport) => self.camera_for_viewport(viewport).is_some_and(|camera| angled(&camera)),
            None => self.session.current_layout == "Model" && angled(&self.view_state.camera.borrow()),
        }
    }

    /// The lines `entity` shows where the view worked in does not look
    /// straight down, the edges of its body with them. `None` in plan and for
    /// one that looks the same in every view.
    pub(super) fn off_plan_outline(&self, entity: &EntityType) -> Option<Vec<WireModel>> {
        let document = &self.session.document;
        if !looks_different(document, entity) || !self.works_off_plan() {
            return None;
        }
        let mut wires = {
            let _back = self.draw_off_plan();
            self.tessellate_one_in(&std::cell::OnceCell::new(), entity)
        };
        let handle = entity.common().handle;
        let edges = match entity {
            EntityType::Extended(extended) => match &extended.data {
                document::entities::ExtendedEntityData::Civil(data) => civil::bodies(data, handle.value(), document)
                    .into_iter()
                    .flat_map(|(_, body)| body.edges)
                    .collect(),
                _ => arch::body_edges(entity, document).unwrap_or_default(),
            },
            _ => Vec::new(),
        };
        if !edges.is_empty() {
            let points = edges.iter().flat_map(|[a, b]| [a.to_array(), b.to_array(), [f64::NAN; 3]]).collect();
            let color = wires.first().map_or([1.0; 4], |wire| wire.color);
            wires.push(WireModel::solid_f64(handle.value().to_string(), points, color, false));
        }
        Some(wires)
    }

    /// The bounds of model space as the view worked in shows it, measured
    /// after [`Self::visible_block_bounds`], which measures the plan. `None`
    /// where that is what the view shows. The `concealed` point clouds are
    /// left out.
    pub(super) fn off_plan_bounds(
        &self,
        block: Handle,
        concealed: &hidden_clouds::HiddenClouds,
    ) -> Option<(glam::DVec3, glam::DVec3)> {
        if block != self.model_space_block_handle() || !self.works_off_plan() {
            return None;
        }
        let handles = self.off_plan_handles(block);
        if handles.is_empty() {
            return None;
        }
        let mut bounds = self.plan_bounds_without(&handles, concealed);
        for wires in self.off_plan_wires_of(block, &handles, None, 0).values() {
            camera_ops::fold_sane_bounds(&mut bounds, camera_ops::rendered_wire_bounds(wires, 0.0));
        }
        let camera = self.view_state.camera.borrow().clone();
        for set in self.with_arch_bodies(Arc::default(), &camera, Handle::NULL, &HashSet::default()).iter() {
            let [x0, y0, z0, x1, y1, z1] = set.instance_aabb.unwrap_or_else(|| {
                let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb.map(f64::from), set.z_aabb.map(f64::from));
                [x0, y0, z0, x1, y1, z1]
            });
            camera_ops::fold_sane_bounds(&mut bounds, Some((glam::DVec3::new(x0, y0, z0), glam::DVec3::new(x1, y1, z1))));
        }
        bounds
    }

    /// `set`, the wires last asked for of the model or an edited block, as
    /// `camera` sees them through `viewport` (none: the Model tab).
    pub(super) fn wires_seen_by(&self, set: WireSet, camera: &view::camera::Camera, viewport: Option<Handle>) -> WireSet {
        if Self::plan_rect_of(camera, 1.0).is_some() {
            return set;
        }
        let block = self.content_render_block_handle();
        let handles = self.off_plan_handles(block);
        if handles.is_empty() {
            return set;
        }
        let epoch = self.epochs.geometry_epoch;
        let base = self.tessellation.last_model_wire_gen.get();
        self.tessellation.off_plan_wires.borrow_mut().retain(|kept| kept.epoch == epoch);
        if let Some(kept) = self.tessellation.off_plan_wires.borrow().iter().find(|kept| kept.base == base) {
            self.tessellation.last_model_wire_gen.set(kept.gen);
            return kept.set.clone();
        }
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        let mut made = self.off_plan_wires_of(block, &handles, viewport, gen);
        // Each object's wires take the place of those it has in plan; one the
        // plan does not show comes last.
        let mut wires = Vec::with_capacity(set.wires.len() + made.values().map(Vec::len).sum::<usize>());
        for wire in set.wires.iter() {
            match Self::handle_from_wire_name(&wire.name).filter(|handle| handles.contains(handle)) {
                Some(handle) => wires.extend(made.remove(&handle).into_iter().flatten()),
                None => wires.push(wire.clone()),
            }
        }
        let mut left: Vec<_> = made.into_iter().collect();
        left.sort_unstable_by_key(|(handle, _)| handle.value());
        wires.extend(left.into_iter().flat_map(|(_, wires)| wires));
        let set = WireSet::new(Arc::new(wires), set.points);
        let mut kept = self.tessellation.off_plan_wires.borrow_mut();
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push(OffPlanWires { epoch, base, gen, bytes: Self::resident_wire_bytes(&set.wires), set: set.clone() });
        self.tessellation.last_model_wire_gen.set(gen);
        set
    }

    /// Whether `wires` is a set of [`Self::wires_seen_by`].
    pub(super) fn is_off_plan_set(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        self.tessellation.off_plan_wires.borrow().iter().any(|kept| Arc::ptr_eq(&kept.set.wires, wires))
    }

    /// The objects of `block` that look different off the plan, themselves
    /// or by a block they place.
    fn off_plan_handles(&self, block: Handle) -> Arc<HashSet<Handle>> {
        let key = (self.epochs.geometry_epoch, block);
        if let Some((known, handles)) = self.memos.off_plan_handles.borrow().as_ref() {
            if *known == key {
                return Arc::clone(handles);
            }
        }
        let document = &self.session.document;
        let is_kind = |entity: &EntityType| looks_different(document, entity);
        let mut memo = std::collections::HashMap::new();
        let record = document.block_records.iter().find(|record| record.handle == block);
        let handles: Arc<HashSet<Handle>> = Arc::new(
            record
                .into_iter()
                .flat_map(|record| record.entity_handles.iter().copied())
                .filter(|handle| {
                    document
                        .get_entity(*handle)
                        .is_some_and(|entity| render_graph::member_leads_to_kind(document, entity, &mut memo, &is_kind))
                })
                .collect(),
        );
        *self.memos.off_plan_handles.borrow_mut() = Some((key, Arc::clone(&handles)));
        handles
    }

    /// The wires of `handles` off the plan, by object.
    fn off_plan_wires_of(
        &self,
        block: Handle,
        handles: &HashSet<Handle>,
        viewport: Option<Handle>,
        gen: u64,
    ) -> HashMap<Handle, Vec<WireModel>> {
        let _back = self.draw_off_plan();
        let (anno, scale) = match viewport {
            Some(viewport) => (Some(self.viewport_annotation_multiplier(viewport)), self.viewport_scale_handle(viewport)),
            None => (
                None,
                annotative::scale_handle_by_name(
                    &self.session.document,
                    &self.session.document.header.current_annotation_scale,
                ),
            ),
        };
        if let Some(viewport) = viewport {
            self.tessellation.viewport_complex_lt.set(self.viewport_complex_lt(viewport, false));
        }
        let mut wires = self.block_wires_and_points(
            block,
            None,
            None,
            None,
            anno,
            scale,
            self.annotation_all_visible(),
            viewport,
            Some(handles),
            None,
        );
        self.tessellation.viewport_complex_lt.set(None);
        self.apply_refedit_fade(&mut wires, self.current_bg());
        if let Some(viewport) = viewport {
            let hidden = self.viewport_hidden_handles(viewport);
            wires = Arc::unwrap_or_clone(self.without_viewport_frozen_members(viewport, Arc::new(wires), &hidden, gen, None));
        }
        let mut made: HashMap<Handle, Vec<WireModel>> = HashMap::default();
        for wire in wires {
            if let Some(handle) = Self::handle_from_wire_name(&wire.name) {
                made.entry(handle).or_default().push(wire);
            }
        }
        made
    }
}

/// Pictures and masks set to show only where they face the screen, by view.
#[derive(Default)]
pub(super) struct FacingLists {
    images: HashMap<Handle, paper::SplitList<ImageModel>>,
    masks: HashMap<Handle, paper::SplitList<HatchModel>>,
}

impl Scene {
    /// Whether the picture or mask `handle` is one that hides when it does
    /// not face the screen, and `camera` sees it at an angle.
    fn hides_at_angle(&self, handle: Option<Handle>, camera: &view::camera::Camera) -> bool {
        use document::entities::{ImageDisplayFlags, WipeoutDisplayFlags};
        let (always, u, v) = match handle.and_then(|handle| self.session.document.get_entity(handle)) {
            Some(EntityType::RasterImage(image)) => {
                (image.flags.contains(ImageDisplayFlags::SHOW_NOT_ALIGNED), image.u_vector, image.v_vector)
            }
            Some(EntityType::Wipeout(mask)) => {
                (mask.flags.contains(WipeoutDisplayFlags::SHOW_NOT_ALIGNED), mask.u_vector, mask.v_vector)
            }
            _ => return false,
        };
        let normal = glam::DVec3::new(u.x, u.y, u.z).cross(glam::DVec3::new(v.x, v.y, v.z)).normalize_or_zero();
        let view = (camera.rotation * glam::Vec3::NEG_Z).as_dvec3();
        !always && normal.dot(view).abs() < 0.9999
    }

    /// `images` without those that hide at the angle `camera` sees them at.
    pub(super) fn images_facing(&self, images: Arc<Vec<ImageModel>>, camera: &view::camera::Camera, viewport: Handle) -> Arc<Vec<ImageModel>> {
        let Some(key) = angle_key(images.iter().map(|image| self.hides_at_angle(image.entity, camera))) else { return images };
        let mut lists = self.memos.facing.borrow_mut();
        lists.images.entry(viewport).or_default().part(&images, key, false, |image| self.hides_at_angle(image.entity, camera))
    }

    /// [`Self::images_facing`] for the masks.
    pub(super) fn masks_facing(&self, masks: Arc<Vec<HatchModel>>, camera: &view::camera::Camera, viewport: Handle) -> Arc<Vec<HatchModel>> {
        let Some(key) = angle_key(masks.iter().map(|mask| self.hides_at_angle(mask.entity, camera))) else { return masks };
        let mut lists = self.memos.facing.borrow_mut();
        lists.masks.entry(viewport).or_default().part(&masks, key, false, |mask| self.hides_at_angle(mask.entity, camera))
    }
}

/// Which of a list hide, as a key; `None` when none does.
fn angle_key(hidden: impl Iterator<Item = bool>) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    let mut any = false;
    for (index, _) in hidden.enumerate().filter(|(_, hidden)| *hidden) {
        index.hash(&mut hasher);
        any = true;
    }
    any.then(|| hasher.finish())
}
