//! Underlay, OLE and region-decoded image rasters drawn again off the UI thread when
//! the view rests on a new zoom step (#3292).
//!
//! At a step, [`Scene::refresh_underlay_resolution`] takes what each raster
//! needs ([`RasterInput`]: the object, its definition, the background, the
//! scale and the view) into a [`ReseedJob`] and draws nothing. The app gives
//! the job to a worker ([`ReseedJob::render`]); the old rasters stay on
//! screen meanwhile. When the worker ends, [`Scene::apply_reseed`] takes each
//! raster whose input is still the one that the scene would use now; a
//! result for an older step, or for an object that changed since, is
//! dropped. The web build has no threads: it draws at once, as before.

use super::*;

/// What drawing an underlay's or an OLE picture's raster needs, taken on
/// the UI thread so that a worker can draw it.
#[derive(Clone, Debug, PartialEq)]
pub enum RasterInput {
    Ole {
        /// Shared, not copied: a frame carries its whole OLE payload, and a
        /// zoom step used to copy every frame's (`Scene::shared_ole`).
        ole: Arc<document::entities::Ole2Frame>,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    },
    Underlay {
        underlay: Box<document::entities::Underlay>,
        definition: Box<document::objects::UnderlayDefinition>,
        background: [f32; 4],
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    },
    /// A raster image with a region decoder: zoomed in, the part in view is
    /// read again from the file at the resolution the view needs
    /// (`ImageModel::from_raster_image_in_view`).
    Image {
        image: Box<document::entities::RasterImage>,
        world_per_pixel: Option<f64>,
        view: Option<[f64; 4]>,
    },
}

impl RasterInput {
    /// The raster, and whether it drew a zoomed-in region.
    pub fn render(&self) -> Option<(ImageModel, bool)> {
        #[cfg(any(test, feature = "test-hooks"))]
        entity::IMAGE_SEEDS.with(|seeds| seeds.set(seeds.get() + 1));
        match self {
            Self::Ole {
                ole,
                world_per_pixel,
                view,
            } => ImageModel::from_ole2frame_in_view(ole, *world_per_pixel, *view),
            Self::Underlay {
                underlay,
                definition,
                background,
                world_per_pixel,
                view,
            } => ImageModel::from_underlay_in_view(
                underlay,
                definition,
                *background,
                *world_per_pixel,
                *view,
            ),
            Self::Image {
                image,
                world_per_pixel,
                view,
            } => ImageModel::from_raster_image_in_view(image, *world_per_pixel, *view),
        }
    }
}

/// The rasters to draw again for a zoom step.
#[derive(Clone, Debug, Default)]
pub struct ReseedJob {
    items: Vec<(Handle, RasterInput)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) viewports: Vec<viewport_rasters::ViewportJob>,
}

/// One object of a finished job: its handle, the input it was drawn from,
/// and its raster with whether it drew a zoomed-in region.
type DrawnRaster = (Handle, RasterInput, Option<(ImageModel, bool)>);

/// A finished [`ReseedJob`]: each object's input and its raster.
#[derive(Clone, Debug)]
pub struct ReseedDone {
    items: Vec<DrawnRaster>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) viewports: Vec<viewport_rasters::ViewportDone>,
}

impl ReseedJob {
    /// Draws the rasters; runs on a worker.
    pub fn render(self) -> ReseedDone {
        ReseedDone {
            #[cfg(not(target_arch = "wasm32"))]
            viewports: self
                .viewports
                .into_iter()
                .filter_map(viewport_rasters::ViewportJob::render)
                .collect(),
            items: self
                .items
                .into_iter()
                .map(|(handle, input)| {
                    let raster = input.render();
                    (handle, input, raster)
                })
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        let count = self.items.len();
        #[cfg(not(target_arch = "wasm32"))]
        let count = count + self.viewports.len();
        count
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Scene {
    /// What drawing the raster of `entity` needs now, for an underlay or an
    /// OLE picture; `None` for other objects, and for an underlay without
    /// its definition.
    pub fn raster_input_for(&self, entity: &EntityType) -> Option<RasterInput> {
        match entity {
            EntityType::Ole2Frame(ole) => {
                let (world_per_pixel, view) = self.ole_raster_scale(ole);
                Some(RasterInput::Ole {
                    ole: self.shared_ole(ole),
                    world_per_pixel,
                    view,
                })
            }
            EntityType::Underlay(u) => match self.session.document.objects.get(&u.definition_handle) {
                Some(document::objects::ObjectType::UnderlayDefinition(def)) => {
                    // A paper-space underlay adjusts to the sheet, not the
                    // canvas, and so does one of model space while a sheet is
                    // in view: it shows through the sheet's viewports, on
                    // the paper.
                    let owner = self.underlay_owner(u);
                    let on_canvas = (owner.is_null() || owner == self.model_space_block_handle())
                        && self.session.current_layout == "Model";
                    let background = if on_canvas {
                        self.view_state.bg_color
                    } else {
                        self.view_state.paper_bg_color
                    };
                    // On a sheet it follows the view of that sheet while it
                    // is the layout in view, and on another sheet keeps the
                    // size used when the view is unknown. Anywhere else it
                    // follows the view the model is seen in.
                    let scale = match self.underlay_sheet(u) {
                        None => Some(&self.raster_refresh.underlay_scale),
                        Some(sheet) if sheet == self.current_layout_block_handle() => {
                            Some(&self.raster_refresh.ole_scale)
                        }
                        Some(_) => None,
                    };
                    let (world_per_pixel, view) =
                        scale.map_or((None, None), |scale| (scale.world_per_pixel, scale.view));
                    Some(RasterInput::Underlay {
                        underlay: u.clone(),
                        definition: Box::new(def.clone()),
                        background,
                        world_per_pixel,
                        view,
                    })
                }
                _ => None,
            },
            EntityType::RasterImage(img) if self.is_region_image(img) => {
                let scale = if self.image_in_model_space(img) {
                    &self.raster_refresh.underlay_scale
                } else if img.common.owner_handle == self.current_layout_block_handle() {
                    &self.raster_refresh.ole_scale
                } else {
                    return None;
                };
                Some(RasterInput::Image {
                    image: img.clone(),
                    world_per_pixel: scale.world_per_pixel,
                    view: scale.view,
                })
            }
            _ => None,
        }
    }

    /// An image whose reference a region decoder reads, so the part in view
    /// can be read again at the view's resolution.
    pub(super) fn is_region_image(&self, img: &document::entities::RasterImage) -> bool {
        crate::media::region_decoder::has_region_decoder(&img.file_path)
    }

    pub(super) fn image_in_model_space(&self, img: &document::entities::RasterImage) -> bool {
        let owner = img.common.owner_handle;
        owner.is_null() || owner == self.model_space_block_handle()
    }

    /// Whether the drawing holds an image [`Self::is_region_image`] picks,
    /// found once per `geometry_epoch`.
    pub(super) fn has_region_images(&self) -> bool {
        let epoch = self.epochs.geometry_epoch;
        if let Some((at, any)) = self.raster_refresh.region_images.get() {
            if at == epoch {
                return any;
            }
        }
        let any = self
            .session
            .document
            .entities()
            .any(|e| matches!(e, EntityType::RasterImage(img) if self.is_region_image(img)));
        self.raster_refresh.region_images.set(Some((epoch, any)));
        any
    }

    /// The block `underlay` lies in. One that is not in the drawing yet is on
    /// its way to the space of the current layout.
    fn underlay_owner(&self, underlay: &document::entities::Underlay) -> Handle {
        let owner = underlay.common.owner_handle;
        if owner.is_null() {
            self.current_layout_block_handle()
        } else {
            owner
        }
    }

    /// The sheet `underlay` lies on, the block of a paper layout; `None` in
    /// model space and in a block definition, where it follows the model
    /// view.
    fn underlay_sheet(&self, underlay: &document::entities::Underlay) -> Option<Handle> {
        let owner = self.underlay_owner(underlay);
        if owner.is_null() || owner == self.model_space_block_handle() {
            return None;
        }
        let layout_blocks = self.session.layout_block_handles();
        self.session.document
            .block_records
            .iter()
            .find(|record| record.handle == owner)
            .is_some_and(|record| !Self::is_block_definition_record(record, &layout_blocks))
            .then_some(owner)
    }

    /// Draws `input` on this thread, as the raster of an object of this
    /// scene: a zoomed-in region marks its scale as using one.
    pub fn render_raster_input(&self, input: &RasterInput) -> Option<ImageModel> {
        let (model, sharp) = input.render()?;
        if sharp {
            self.mark_region_used(input);
        }
        Some(model)
    }

    fn mark_region_used(&self, input: &RasterInput) {
        match input {
            RasterInput::Ole { .. } => self.raster_refresh.ole_scale.region_used.set(true),
            RasterInput::Underlay { underlay, .. } if self.underlay_sheet(underlay).is_some() => {
                self.raster_refresh.ole_scale.region_used.set(true)
            }
            RasterInput::Image { image, .. } if !self.image_in_model_space(image) => {
                self.raster_refresh.ole_scale.region_used.set(true)
            }
            RasterInput::Underlay { .. } | RasterInput::Image { .. } => {
                self.raster_refresh.underlay_scale.region_used.set(true)
            }
        }
    }

    /// The scale and view an OLE picture is drawn for: pictures of the
    /// layout in view follow its scale; others keep the size used when the
    /// view is unknown.
    fn ole_raster_scale(
        &self,
        ole: &document::entities::Ole2Frame,
    ) -> (Option<f64>, Option<[f64; 4]>) {
        if ole.common.owner_handle == self.current_layout_block_handle() {
            let scale = &self.raster_refresh.ole_scale;
            (scale.world_per_pixel, scale.view)
        } else {
            (None, None)
        }
    }

    /// A shared copy of `ole` for a raster worker. The copy taken at this
    /// `geometry_epoch` is reused only while it still equals the frame;
    /// otherwise a fresh one is taken. A zoom step copies no payload while
    /// the drawing is unchanged, and never hands out a stale one.
    fn shared_ole(&self, ole: &document::entities::Ole2Frame) -> Arc<document::entities::Ole2Frame> {
        let handle = ole.common.handle;
        let epoch = self.epochs.geometry_epoch;
        let mut shares = self.raster_refresh.ole_shares.borrow_mut();
        if let Some((at, shared)) = shares.get(&handle) {
            if *at == epoch && **shared == *ole {
                return Arc::clone(shared);
            }
        }
        // Copies of an older drawing state go together.
        shares.retain(|_, (at, _)| *at == epoch);
        let shared = Arc::new(ole.clone());
        shares.insert(handle, (epoch, Arc::clone(&shared)));
        shared
    }

    /// Whether `input` is what [`Self::raster_input_for`] would make for
    /// `entity` now, compared in place: no copy of the OLE payload.
    fn raster_input_current(&self, entity: &EntityType, input: &RasterInput) -> bool {
        match (entity, input) {
            (
                EntityType::Ole2Frame(ole),
                RasterInput::Ole {
                    ole: drawn,
                    world_per_pixel,
                    view,
                },
            ) => (*world_per_pixel, *view) == self.ole_raster_scale(ole) && **drawn == **ole,
            (EntityType::Ole2Frame(_), _) => false,
            _ => self.raster_input_for(entity).as_ref() == Some(input),
        }
    }

    /// Handles of the OLE frames and underlays in `entities()` order, found
    /// once per `geometry_epoch` instead of walking every entity at each
    /// zoom step (#3992).
    #[cfg(not(target_arch = "wasm32"))]
    fn raster_source_handles(&self) -> Vec<Handle> {
        let epoch = self.epochs.geometry_epoch;
        if let Some((at, handles)) = self.raster_refresh.raster_sources.borrow().as_ref() {
            if *at == epoch {
                return handles.clone();
            }
        }
        let handles: Vec<Handle> = self
            .session
            .document
            .entities()
            .filter(|e| {
                matches!(e, EntityType::Ole2Frame(_) | EntityType::Underlay(_))
                    || matches!(e, EntityType::RasterImage(img) if self.is_region_image(img))
            })
            .map(|e| e.common().handle)
            .collect();
        *self.raster_refresh.raster_sources.borrow_mut() = Some((epoch, handles.clone()));
        handles
    }

    /// Adds the rasters of the objects `matches` picks to the job that waits
    /// for a worker; an object already in it takes its new input.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn queue_reseed(&mut self, matches: impl Fn(&EntityType) -> bool) {
        // Only OLE frames, underlays and region-decoded images have rasters
        // (`raster_input_for`), so
        // their handles pick the same objects, in the same order, as walking
        // every entity did.
        let items: Vec<(Handle, RasterInput)> = self
            .raster_source_handles()
            .into_iter()
            .filter_map(|handle| self.session.document.get_entity(handle))
            .filter(|entity| matches(entity))
            .filter_map(|entity| Some((entity.common().handle, self.raster_input_for(entity)?)))
            .collect();
        let job = self.raster_refresh.pending_reseed.get_or_insert_with(ReseedJob::default);
        for (handle, input) in items {
            job.items.retain(|(queued, _)| *queued != handle);
            job.items.push((handle, input));
        }
    }

    /// Notes that grip `grip_id` of an image is about to change, or changed,
    /// its clip boundary alone. A large orthophoto takes a second to read
    /// again, too long for the UI thread: the bump of the edit cuts the
    /// picture shown and a worker reads the part in view.
    pub fn note_clip_edit(&mut self, handle: Handle, grip_id: usize) {
        if grip_id >= crate::entities::raster_image::CLIP_GRIP_BASE
            && matches!(self.session.document.get_entity(handle),
                Some(EntityType::RasterImage(img)) if self.is_region_image(img))
        {
            self.raster_refresh.recut_images.insert(handle);
        }
    }

    /// The picture shown of a region-decoded image cut to its clip as it is
    /// now, instead of read again: after an edit of the clip alone, which
    /// also asks a worker for the part in view, and when a drag that has
    /// changed nothing yet hides the image. `false` when it has to be read.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn recut_image(&mut self, handle: Handle) -> bool {
        let edited = self.raster_refresh.recut_images.remove(&handle);
        if !edited && !self.previews.preview_hidden.contains(&handle) {
            return false;
        }
        let recut = match self.session.document.get_entity(handle) {
            Some(EntityType::RasterImage(img)) if self.is_region_image(img) => {
                self.models.images.get(&handle).map(|shown| shown.reclipped(img))
            }
            _ => None,
        };
        let Some(model) = recut else {
            return false;
        };
        self.models.images.insert(handle, model);
        if edited {
            self.queue_reseed(|entity| entity.common().handle == handle);
        }
        true
    }

    /// Whether a job waits for a worker: an edit made it while the view was
    /// still, so a tick has to be asked for to start it.
    pub fn reseed_waits(&self) -> bool {
        self.raster_refresh.pending_reseed.as_ref().is_some_and(|job| !job.is_empty())
    }

    /// The job that waits for a worker, if a zoom step or an edit made one.
    pub fn take_reseed_job(&mut self) -> Option<ReseedJob> {
        self.raster_refresh.pending_reseed.take().filter(|job| !job.is_empty())
    }

    /// Takes the rasters of a finished job: each one whose input is still
    /// the one this scene would use now replaces the object's raster.
    /// Returns how many it took.
    pub fn apply_reseed(&mut self, done: ReseedDone) -> usize {
        let mut changes = Vec::new();
        for (handle, input, raster) in done.items {
            let current = self
                .session
                .document
                .get_entity(handle)
                .is_some_and(|entity| self.raster_input_current(entity, &input));
            if !current {
                continue;
            }
            self.models.images.remove(&handle);
            if let Some((model, sharp)) = raster {
                if sharp {
                    self.mark_region_used(&input);
                }
                self.models.images.insert(handle, model);
            }
            self.raster_refresh.fresh_images.insert(handle);
            changes.push((handle, ChangeKind::Modified));
        }
        let taken = changes.len();
        #[cfg(not(target_arch = "wasm32"))]
        let accepted = self.apply_viewport_rasters(done.viewports);
        if taken > 0 {
            // A re-delivered raster is derived data: the entity, its draw
            // order and every wire are untouched, so this takes no geometry
            // bump. Bumping would drop every viewport cache and re-walk the
            // whole drawing on the UI thread right after the view settled —
            // the hitch that made every zoom rest feel broken (#3339). The
            // fresh pixels go into the cached gathered lists directly, and
            // the GPU re-uploads them off the pixel-buffer identity.
            let handles: Vec<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
            #[cfg(not(target_arch = "wasm32"))]
            self.patch_reseed_images(&handles);
            #[cfg(target_arch = "wasm32")]
            self.patch_image_caches(self.epochs.geometry_epoch, &handles);
        }
        self.raster_refresh.fresh_images.clear();
        #[cfg(not(target_arch = "wasm32"))]
        let taken = taken + accepted;
        taken
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::entities::traits::EntityTypeOps;
    use document::types::Vector3;
    use std::time::Duration;

    fn seeds() -> usize {
        entity::IMAGE_SEEDS.with(std::cell::Cell::get)
    }

    /// An image whose file was missing at open and whose path is then set
    /// right is read again at the view's resolution: refreshing the images
    /// in place keeps the geometry epoch, so the sources a zoom step reads
    /// are found again instead of kept from when the file was missing.
    #[test]
    fn an_image_found_after_a_path_change_is_read_again_on_zoom() {
        crate::media::region_decoder::PatternDecoder::install();
        let mut scene = Scene::new();
        let image = document::entities::RasterImage::new(
            "missing-300x200.nowhere",
            Vector3::ZERO,
            300.0,
            200.0,
        );
        let handle = scene.add_entity(EntityType::RasterImage(Box::new(image)));
        assert!(!scene.has_region_images());
        assert!(scene.raster_source_handles().is_empty());
        let epoch = scene.epochs.geometry_epoch;
        let EntityType::RasterImage(image) = scene
            .session
            .document
            .get_entity_mut(handle)
            .expect("the image")
        else {
            unreachable!("added as an image")
        };
        image.file_path = "found-300x200.pattern".into();
        scene.refresh_images_in_place(|_| false);
        assert_eq!(scene.epochs.geometry_epoch, epoch, "no geometry bump");
        assert!(scene.has_region_images());
        assert_eq!(scene.raster_source_handles(), vec![handle]);
    }

    /// Four PDF underlays of a one-inch page, side by side in model space.
    fn model_with_underlays(name: &str) -> (Scene, Vec<Handle>) {
        use printpdf::{Mm, PdfDocument, PdfPage, PdfSaveOptions};
        let mut pdf = PdfDocument::new("reseed worker");
        pdf.pages.push(PdfPage::new(Mm(25.4), Mm(25.4), Vec::new()));
        let bytes = pdf.save(&PdfSaveOptions::default(), &mut Vec::new());
        let path = format!("memory://reseed-worker-{name}.pdf");
        crate::scene::model::pdf_raster::register_source(&path, std::sync::Arc::new(bytes));
        let mut scene = Scene::new();
        let definition = scene.session.document.allocate_handle();
        scene.session.document.objects.insert(
            definition,
            document::objects::ObjectType::UnderlayDefinition(
                document::objects::UnderlayDefinition::pdf(&path, "1"),
            ),
        );
        let handles = (0..4)
            .map(|k| {
                let mut underlay = document::entities::Underlay::pdf();
                underlay.definition_handle = definition;
                underlay.insertion_point = Vector3::new(f64::from(k) * 2.0, 0.0, 0.0);
                scene.add_entity(EntityType::Underlay(Box::new(underlay)))
            })
            .collect();
        (scene, handles)
    }

    /// Zooms to `[x0, y0]`–`[x1, y1]` in a 1000-pixel square view and lets
    /// the view rest; the job is left for the caller.
    fn rest_at(scene: &mut Scene, x0: f32, y0: f32, x1: f32, y1: f32) {
        scene.zoom_to_window(glam::Vec3::new(x0, y0, 0.0), glam::Vec3::new(x1, y1, 0.0));
        scene.set_render_pixel_scale(1000.0, 1000.0);
        let start = iced::time::Instant::now();
        scene.refresh_underlay_resolution(start);
        scene.refresh_underlay_resolution(start + Duration::from_millis(200));
    }

    fn pixels(scene: &Scene, handles: &[Handle]) -> Vec<std::sync::Arc<Vec<u8>>> {
        handles
            .iter()
            .map(|handle| std::sync::Arc::clone(&scene.models.images[handle].pixels))
            .collect()
    }

    /// A zoom step draws nothing on the UI thread: the old rasters stay
    /// until the worker's result is taken, and taking it draws nothing.
    #[test]
    fn a_zoom_step_draws_nothing_on_the_ui_thread() {
        let (mut scene, handles) = model_with_underlays("ui-thread");
        let old = pixels(&scene, &handles);
        let before = seeds();
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        assert_eq!(seeds(), before, "no render at the zoom step");
        assert!(
            !scene.underlay_resolution_stale(),
            "no more frames are asked for"
        );
        let shown = pixels(&scene, &handles);
        assert!(
            old.iter()
                .zip(&shown)
                .all(|(a, b)| std::sync::Arc::ptr_eq(a, b)),
            "the old rasters stay on screen"
        );
        let job = scene.take_reseed_job().expect("a job for the worker");
        assert!(scene.take_reseed_job().is_none(), "the job is taken once");
        let done = job.render();
        let drawn = seeds();
        assert_eq!(
            drawn - before,
            handles.len(),
            "the worker draws each one once"
        );
        assert_eq!(scene.apply_reseed(done), handles.len());
        assert_eq!(seeds(), drawn, "taking the result draws nothing again");
        let new = pixels(&scene, &handles);
        assert!(
            old.iter()
                .zip(&new)
                .all(|(a, b)| !std::sync::Arc::ptr_eq(a, b)),
            "the new rasters replace the old"
        );
    }

    /// Taking a reseed patches the cached gathered image list in place: the
    /// next frame reuses the same list with the fresh pixels instead of
    /// re-walking the whole drawing for a rebuild after the view settled.
    #[test]
    fn a_reseed_patches_the_cached_image_list_in_place() {
        let (mut scene, handles) = model_with_underlays("patch-cache");
        // Warm the gather cache the way a rendered frame does; only the list's
        // address is kept, so the patch is free to splice the list in place.
        let cached_ptr = std::sync::Arc::as_ptr(&scene.images_arc()) as usize;
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        let done = scene.take_reseed_job().expect("a job for the worker").render();
        assert_eq!(scene.apply_reseed(done), handles.len());
        let patched = scene.images_arc();
        assert_eq!(
            std::sync::Arc::as_ptr(&patched) as usize,
            cached_ptr,
            "the cached list is reused, not rebuilt"
        );
        for model in patched.iter() {
            let entity = model.entity.expect("each gathered model names its entity");
            let fresh = &scene.models.images[&entity];
            assert!(
                std::sync::Arc::ptr_eq(&model.pixels, &fresh.pixels),
                "the list carries the reseeded raster's pixels"
            );
        }
        let entities: std::collections::HashSet<_> =
            patched.iter().filter_map(|model| model.entity).collect();
        assert_eq!(entities.len(), handles.len(), "each entity is gathered once");
    }

    /// A raster of a zoomed-in region holds the whole page and the region,
    /// each drawn by its own triangles: the cached gathered list takes the
    /// triangles with the pixels.
    #[test]
    fn a_reseed_gives_the_cached_list_the_triangles_of_a_zoomed_in_region() {
        let (mut scene, handles) = model_with_underlays("region-triangles");
        // Warm the gather cache the way a rendered frame does.
        let whole = scene.images_arc();
        assert_eq!(whole[0].verts.len(), 6, "the page alone is two triangles");
        rest_at(&mut scene, 0.4, 0.4, 0.6, 0.6);
        let done = scene.take_reseed_job().expect("a job").render();
        scene.apply_reseed(done);

        let fresh = scene.models.images[&handles[0]].clone();
        assert!(
            fresh.verts.len() > 6,
            "the region is cut out of the page: {} corners",
            fresh.verts.len()
        );
        let shown = scene.images_arc();
        let cached = shown
            .iter()
            .find(|model| model.entity == Some(handles[0]))
            .expect("the underlay is in the list");
        assert!(
            std::sync::Arc::ptr_eq(&cached.pixels, &fresh.pixels),
            "the list has the new raster"
        );
        let corners = |model: &ImageModel| -> Vec<([f32; 3], [f32; 2])> {
            model.verts.iter().map(|v| (v.pos, v.uv)).collect()
        };
        assert_eq!(
            corners(cached),
            corners(&fresh),
            "and draws it with the raster's own triangles"
        );
    }

    /// An underlay in a block that stands upright and is cut: read again, it stays
    /// where the block puts it, and cut.
    #[test]
    fn a_reseed_keeps_the_cut_of_an_upright_block() {
        use crate::entities::transform::WorkingPlane;
        let (mut scene, handles) = model_with_underlays("upright-cut");
        let page = scene.session.document.get_entity(handles[0]).cloned().expect("a page");
        scene.erase_entities(&handles);
        scene.define_block_raw("PANEL", Vector3::ZERO, vec![page]);
        let mut panel = document::entities::Insert::new("PANEL", Vector3::ZERO);
        panel.normal = Vector3::new(0.0, -1.0, 0.0);
        let panel = scene.add_entity(EntityType::Insert(Box::new(panel)));
        let front = WorkingPlane::of_normal(glam::DVec3::NEG_Y);
        let document = &mut scene.session.document;
        let (boundary, extents) = ([[0.25, -1.0], [0.75, 2.0]], ([0.0; 2], [1.0; 2]));
        assert!(pick::xclip::set_insert_clip_on(document, panel, front, &boundary, false, extents));
        scene.rebuild_derived_caches();
        let shown = |scene: &Scene| -> (usize, [glam::DVec3; 2]) {
            let list = scene.images_arc();
            let [model] = &list[..] else {
                panic!("{} pictures", list.len());
            };
            let triangles = model.shown_triangles();
            let points = triangles.iter().map(|v| glam::DVec3::from(split_sum(v.pos, v.pos_low)));
            let ends = [glam::DVec3::MAX, glam::DVec3::MIN];
            let ends = points.fold(ends, |[lo, hi], at| [lo.min(at), hi.max(at)]);
            (std::sync::Arc::as_ptr(&list) as usize, ends)
        };
        let cut = [glam::DVec3::new(0.25, 0.0, 0.0), glam::DVec3::new(0.75, 0.0, 1.0)];
        let (list, before) = shown(&scene);
        assert!((0..2).all(|end| before[end].abs_diff_eq(cut[end], 1e-6)), "{before:?}");
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        let done = scene.take_reseed_job().expect("a job for the worker").render();
        assert_eq!(scene.apply_reseed(done), 1);
        let (same_list, after) = shown(&scene);
        assert_eq!(same_list, list, "the list is patched in place");
        assert!((0..2).all(|end| after[end].abs_diff_eq(cut[end], 1e-6)), "{after:?}");
    }

    /// The frame of the scene as it is now, on a canvas of the size the
    /// views of these tests rest at, and the signature of each viewport.
    fn frame(scene: &Scene) -> (crate::scene::view::render::Primitive, Vec<u64>) {
        let canvas = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let primitive = scene.build_viewports(
            canvas,
            document::entities::ViewportRenderMode::Wireframe2D,
            None,
            false,
            false,
            [1.0; 4],
        );
        let signatures = primitive.frame_signatures(canvas);
        (primitive, signatures)
    }

    /// A frame with the same signature as the one before it is not drawn
    /// again, and its rasters are not uploaded: the frame after a reseed
    /// has another signature, though the view and the geometry are the same.
    #[test]
    fn the_frame_after_a_reseed_is_another_frame() {
        let (mut scene, handles) = model_with_underlays("another-frame");
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        // The frame on screen while the worker draws. The renderer keeps the
        // lists of the frame it drew, as `shown` does here.
        let (shown, before) = frame(&scene);
        let (_, again) = frame(&scene);
        assert_eq!(before, again, "the view at rest is one frame");

        let done = scene
            .take_reseed_job()
            .expect("a job for the worker")
            .render();
        assert_eq!(scene.apply_reseed(done), handles.len());
        let (drawn, after) = frame(&scene);
        assert_ne!(before, after, "the new rasters make another frame");
        assert!(
            !std::sync::Arc::ptr_eq(&shown.viewports[0].images, &drawn.viewports[0].images),
            "with another list than the one the renderer has, so they are uploaded"
        );
    }

    /// A result for an older zoom step is dropped; the newer one is taken.
    #[test]
    fn a_result_for_an_older_step_is_dropped() {
        let (mut scene, handles) = model_with_underlays("older-step");
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        let older = scene.take_reseed_job().expect("a job").render();
        rest_at(&mut scene, 0.0, 0.0, 2.0, 2.0);
        let newer = scene.take_reseed_job().expect("a job").render();
        assert_eq!(
            scene.apply_reseed(older),
            0,
            "the older step's rasters are dropped"
        );
        assert_eq!(scene.apply_reseed(newer), handles.len());
    }

    /// An object changed while the worker draws keeps the raster its edit
    /// drew; the others take theirs.
    #[test]
    fn a_changed_object_keeps_its_own_raster() {
        let (mut scene, handles) = model_with_underlays("changed");
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        let done = scene.take_reseed_job().expect("a job").render();
        if let Some(EntityType::Underlay(u)) = scene.session.document.get_entity_mut(handles[0]) {
            u.fade = 50;
        }
        scene.bump_entities(&[(handles[0], ChangeKind::Modified)]);
        let edited = std::sync::Arc::clone(&scene.models.images[&handles[0]].pixels);
        assert_eq!(scene.apply_reseed(done), handles.len() - 1);
        assert!(
            std::sync::Arc::ptr_eq(&edited, &scene.models.images[&handles[0]].pixels),
            "the edited underlay keeps the raster of its edit"
        );
    }

    /// A raster of a zoomed-in region marks its scale, when the result is
    /// taken, so that leaving the region asks for frames again.
    #[test]
    fn a_zoomed_in_region_is_marked_when_taken() {
        let (mut scene, _) = model_with_underlays("region");
        rest_at(&mut scene, 0.4, 0.4, 0.6, 0.6);
        assert!(!scene.raster_refresh.underlay_scale.region_used.get(), "nothing drawn yet");
        let done = scene.take_reseed_job().expect("a job").render();
        scene.apply_reseed(done);
        assert!(
            scene.raster_refresh.underlay_scale.region_used.get(),
            "the region is marked"
        );
        scene.zoom_to_window(
            glam::Vec3::new(4.0, 4.0, 0.0),
            glam::Vec3::new(4.2, 4.2, 0.0),
        );
        assert!(
            scene.underlay_resolution_stale(),
            "leaving the region asks for frames"
        );
    }

    /// A DWF underlay of a sheet 300 by 200 with one picture, 4000 pixels by
    /// 2 over the box 0,100 to 300,101: more pixels than it is shown with
    /// whole.
    fn model_with_sheet_picture(name: &str) -> (Scene, Handle) {
        use crate::scene::model::underlay_vector::dwf_samples;
        let picture = dwf_samples::image(0x0006, [4000, 2], [0, 100], [300, 1], &[90; 24_000]);
        let path = format!("memory://reseed-sheet-{name}.dwf");
        crate::scene::model::pdf_raster::register_source(
            &path,
            std::sync::Arc::new(dwf_samples::package(&[&picture])),
        );
        let mut scene = Scene::new();
        let definition = scene.session.document.allocate_handle();
        scene.session.document.objects.insert(
            definition,
            document::objects::ObjectType::UnderlayDefinition(
                document::objects::UnderlayDefinition::dwf(&path, "Sheet"),
            ),
        );
        let mut underlay = document::entities::Underlay::new(document::entities::UnderlayType::Dwf);
        underlay.definition_handle = definition;
        let handle = scene.add_entity(EntityType::Underlay(Box::new(underlay)));
        (scene, handle)
    }

    /// Zoomed in on the picture of a DWF underlay's sheet, the worker draws
    /// the part in view again from the picture's pixels.
    #[test]
    fn a_zoom_step_draws_the_view_of_a_sheets_picture_again() {
        let (mut scene, handle) = model_with_sheet_picture("zoom");
        let whole = scene.models.images[&handle].clone();
        assert_eq!(whole.width, 3072, "the picture is shown reduced");

        rest_at(&mut scene, 10.0, 99.0, 14.0, 103.0);
        let done = scene.take_reseed_job().expect("a job").render();
        assert_eq!(scene.apply_reseed(done), 1);

        let model = &scene.models.images[&handle];
        assert!(
            model.height > whole.height && model.verts.len() > whole.verts.len(),
            "the view's part is in the raster: {} rows, {} corners",
            model.height,
            model.verts.len()
        );
        assert_eq!(model.corners, whole.corners, "at the same place");
    }

    /// Two zoom steps before the worker starts make one job, with the
    /// newer input of each object.
    #[test]
    fn a_job_keeps_one_input_for_each_object() {
        let (mut scene, handles) = model_with_underlays("one-input");
        rest_at(&mut scene, 0.0, 0.0, 8.0, 8.0);
        rest_at(&mut scene, 0.0, 0.0, 2.0, 2.0);
        let job = scene.take_reseed_job().expect("a job");
        assert_eq!(job.len(), handles.len());
        assert_eq!(scene.apply_reseed(job.render()), handles.len());
    }

    /// A clipped image shown by its sharp region, the view resting on it.
    fn clipped_photo(side: f64) -> (Scene, Handle) {
        use document::entities::{ClipBoundary, ImageDisplayFlags};
        use document::types::Vector2;
        crate::media::region_decoder::PatternDecoder::install();
        let mut image = document::entities::RasterImage::new(
            &format!("dragged-clip-{side}x{side}.pattern"),
            Vector3::ZERO,
            side,
            side,
        );
        image.clipping_enabled = true;
        image.flags |= ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
        image.clip_boundary = ClipBoundary::polygonal(
            [(0.1, 0.1), (0.8, 0.1), (0.8, 0.8), (0.1, 0.8), (0.1, 0.1)]
                .map(|(x, y)| Vector2::new(x * side, y * side))
                .to_vec(),
        );
        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::RasterImage(Box::new(image)));
        scene.images_arc();
        let (from, to) = ((0.45 * side) as f32, (0.55 * side) as f32);
        rest_at(&mut scene, from, from, to, to);
        if let Some(job) = scene.take_reseed_job() {
            scene.apply_reseed(job.render());
        }
        (scene, handle)
    }

    /// Taking and placing a vertex reads no pixels on the UI thread either:
    /// the worker is asked for the part in view, and ends with the picture
    /// drawn for the clip as it was placed. Any other edit reads at once.
    #[test]
    fn placing_a_clip_vertex_leaves_reading_the_picture_to_a_worker() {
        use crate::entities::raster_image::CLIP_GRIP_BASE;
        let (mut scene, handle) = clipped_photo(12000.0);
        let change = [(handle, ChangeKind::Modified)];
        let read = seeds();
        scene.previews.preview_hidden.insert(handle);
        scene.bump_entities(&change);
        assert!(scene.take_reseed_job().is_none(), "nothing changed yet");
        let point = glam::DVec3::new(5500.0, 6500.0, 0.0);
        scene.apply_grip(handle, CLIP_GRIP_BASE + 2, GripApply::Absolute(point));
        scene.previews.preview_hidden.remove(&handle);
        scene.bump_entities(&change);
        assert_eq!(seeds(), read, "nothing is read on the UI thread");
        assert!(scene.reseed_waits(), "a tick is asked for to start the worker");
        let job = scene.take_reseed_job().expect("the worker reads the part in view");
        assert_eq!(scene.apply_reseed(job.render()), 1);
        let entity = scene.session.document.get_entity(handle).expect("the image").clone();
        let fresh = scene.image_seed_for(&entity).expect("the picture");
        assert_eq!(scene.models.images[&handle].pixels, fresh.pixels);
        assert_eq!(scene.images_arc()[0].verts.len(), fresh.verts.len());

        let read = seeds();
        scene.bump_entities(&change);
        assert_eq!(seeds(), read + 1, "another edit reads the picture");
    }

    /// Dragging a vertex of an image's clip boundary cuts the picture shown
    /// anew at each move and reads no pixels: with a large orthophoto every
    /// move used to decode the part in view and build its texture again.
    #[test]
    fn dragging_a_clip_vertex_cuts_the_picture_shown_and_reads_no_pixels() {
        use crate::entities::raster_image::CLIP_GRIP_BASE;
        let (mut scene, handle) = clipped_photo(12000.0);
        let shown = scene.models.images[&handle].clone();
        assert!(shown.atlas.is_some(), "the part in view is drawn sharp");
        let before = scene.images_arc();
        let grip = CLIP_GRIP_BASE + 2;
        let home = scene
            .session
            .document
            .get_entity(handle)
            .expect("the image")
            .grips()
            .into_iter()
            .find(|g| g.id == grip)
            .expect("the boundary vertex")
            .world;
        let read = seeds();
        for step in 1..=5 {
            let point = home + glam::DVec3::new(-700.0 * f64::from(step), 900.0, 0.0);
            scene.apply_grip(handle, grip, GripApply::Absolute(point));
        }
        assert_eq!(seeds(), read, "no move draws the picture again");
        let dragged = scene.models.images[&handle].clone();
        assert!(std::sync::Arc::ptr_eq(&dragged.pixels, &shown.pixels));
        let corners = |model: &ImageModel| -> Vec<([f32; 3], [f32; 2])> {
            model.verts.iter().map(|v| (v.pos, v.uv)).collect()
        };
        assert_ne!(corners(&dragged), corners(&shown), "the cut follows the vertex");
        let after = scene.images_arc();
        assert!(!std::sync::Arc::ptr_eq(&before, &after), "a new list is uploaded");
        assert_eq!(corners(&after[0]), corners(&dragged), "and it has the new cut");
        // Back where it was, the cut is the one the picture was drawn with.
        scene.apply_grip(handle, grip, GripApply::Absolute(home));
        assert_eq!(corners(&scene.models.images[&handle]), corners(&shown));
    }
}
