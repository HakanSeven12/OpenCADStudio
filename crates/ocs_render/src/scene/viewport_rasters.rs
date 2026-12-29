//! Image detail follows each visible viewport independently. The gathered
//! list supplies the placement and visibility of each nested occurrence.
use super::model::image_model::IMAGE_REGION_SIDE;
use super::paper::SheetRasterView;
use super::raster_scale::RasterScale;
use super::{EntityType, Handle, ImageModel, Scene};
use document::entities::RasterImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(super) struct ViewportRasters {
    scale: RasterScale,
    source: Weak<Vec<ImageModel>>,
    cancel: Option<Arc<AtomicBool>>,
    display: Option<Arc<Vec<ImageModel>>>,
}

impl ViewportRasters {
    fn matches(&self, images: &Arc<Vec<ImageModel>>) -> bool {
        std::ptr::eq(self.source.as_ptr(), Arc::as_ptr(images))
    }

    fn cancel_job(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for ViewportRasters {
    fn drop(&mut self) {
        self.cancel_job();
    }
}

#[derive(Clone, Debug)]
pub(super) struct ViewportJob {
    viewport: Handle,
    cancel: Arc<AtomicBool>,
    images: Arc<Vec<ImageModel>>,
    occurrences: Vec<(usize, RasterImage)>,
    world_per_pixel: f64,
    view: [f64; 4],
}

#[derive(Clone, Debug)]
pub(super) struct ViewportDone {
    viewport: Handle,
    cancel: Arc<AtomicBool>,
    images: Arc<Vec<ImageModel>>,
}

impl ViewportJob {
    pub(super) fn render(self) -> Option<ViewportDone> {
        let mut images = self.images;
        for (index, mut image) in self.occurrences {
            if self.cancel.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(sharp) =
                images[index].sample_placement(&mut image, self.world_per_pixel, self.view)
            {
                Arc::make_mut(&mut images)[index] = sharp;
            }
        }
        Some(ViewportDone {
            viewport: self.viewport,
            cancel: self.cancel,
            images,
        })
    }
}

impl Scene {
    pub(super) fn viewport_display(
        &self,
        viewport: Handle,
        images: Arc<Vec<ImageModel>>,
    ) -> Arc<Vec<ImageModel>> {
        self.raster_refresh
            .viewport_rasters
            .get(&viewport)
            .filter(|state| state.matches(&images))
            .and_then(|state| state.display.clone())
            .unwrap_or(images)
    }

    fn viewport_raster_sources(&self, viewport: Handle) -> Arc<Vec<ImageModel>> {
        if viewport.is_null() {
            self.base_images_arc()
        } else {
            self.base_images_for_viewport(viewport, &self.viewport_hidden_handles(viewport))
        }
    }

    fn raster_views(&self) -> Vec<SheetRasterView> {
        if !self.has_region_images() {
            return Vec::new();
        }
        if self.session.current_layout != "Model" {
            let mut views = self.sheet_raster_views();
            views.retain(|view| view.bounds.is_some());
            return views;
        }
        // Direct images in Model already use the original entity reseed.
        // An image in a block can occur at several scales and positions.
        if self.models.images.keys().any(|&h| {
            matches!(self.session.document.get_entity(h),
                Some(EntityType::RasterImage(img)) if !self.image_in_model_space(img) && self.is_region_image(img))
        }) {
            if let (Some(world_per_pixel), Some(bounds)) =
                (self.layout_world_per_pixel(), self.plan_view_rect())
            {
                return vec![SheetRasterView { handle: Handle::NULL, world_per_pixel, bounds: Some(bounds) }];
            }
        }
        Vec::new()
    }

    pub(super) fn viewport_rasters_stale(&self) -> bool {
        let states = &self.raster_refresh.viewport_rasters;
        let views = self.raster_views();
        states.len() != views.len()
            || views.iter().any(|view| {
                states.get(&view.handle).is_none_or(|state| {
                    state.scale.stale(
                        view.world_per_pixel,
                        view.bounds,
                        &self.session.current_layout,
                    ) || !state.matches(&self.viewport_raster_sources(view.handle))
                })
            })
    }

    pub(super) fn refresh_viewport_rasters(&mut self, now: iced::time::Instant) {
        let views = self.raster_views();
        self.raster_refresh
            .viewport_rasters
            .retain(|handle, _| views.iter().any(|view| view.handle == *handle));
        for view in views {
            let images = self.viewport_raster_sources(view.handle);
            let state = self
                .raster_refresh
                .viewport_rasters
                .entry(view.handle)
                .or_default();
            if !state.matches(&images) {
                *state = ViewportRasters::default();
                state.source = Arc::downgrade(&images);
            }
            if !state.scale.settle(
                view.world_per_pixel,
                view.bounds,
                &self.session.current_layout,
                self.epochs.camera_generation,
                now,
            ) {
                continue;
            }
            state.cancel_job();
            let occurrences: Vec<_> = images
                .iter()
                .enumerate()
                .filter_map(|(index, placed)| {
                    if view.handle.is_null() && placed.render_instance.is_none() {
                        return None;
                    }
                    let EntityType::RasterImage(img) =
                        self.session.document.get_entity(placed.entity?)?
                    else {
                        return None;
                    };
                    crate::media::region_decoder::has_region_decoder(&img.file_path)
                        .then(|| (index, img.clone()))
                })
                .collect();
            if occurrences.is_empty() {
                continue;
            }
            // Even an empty crop must follow a pan into the picture. Keep
            // the normal pan margin and sample at the fine end of the step.
            let (Some(mut view_rect), Some(step)) = (view.bounds, state.scale.world_per_pixel)
            else {
                continue;
            };
            let world_per_pixel = step / 2f64.powf(0.25);
            // Give visible pixels priority over the pan margin. A full-size
            // high-DPI viewport can already fill the decoder's pixel budget.
            for axis in 0..2 {
                let length = view_rect[axis + 2] - view_rect[axis];
                let spare = (f64::from(IMAGE_REGION_SIDE) * world_per_pixel - length).max(0.0);
                let margin = 0.5 * length.min(spare);
                view_rect[axis] -= margin;
                view_rect[axis + 2] += margin;
            }
            state.scale.view = Some(view_rect);
            state.scale.region_used.set(true);
            let cancel = Arc::new(AtomicBool::new(false));
            state.cancel = Some(Arc::clone(&cancel));
            let job = self
                .raster_refresh
                .pending_reseed
                .get_or_insert_with(Default::default);
            job.viewports.retain(|job| job.viewport != view.handle);
            job.viewports.push(ViewportJob {
                viewport: view.handle,
                cancel,
                images,
                occurrences,
                world_per_pixel,
                view: view_rect,
            });
        }
    }

    // A worker can also return e.g. a PDF in the same list. Splice those
    // pixels into both copies together. Losing the source link here would
    // discard every fresh crop and request a second decode after each zoom.
    pub(super) fn patch_reseed_images(&mut self, handles: &[Handle]) {
        // The Model list can sit idle while the camera of a paper viewport
        // moves. A worker returning fresh pixels must not evict that list
        // just because it missed a frame. Apply the same journal and draw
        // depth checks as base_images_arc, without gathering a missing list.
        // The splice still rejects clones it cannot place.
        let model = self.model_space_block_handle();
        if let Some((stamp, _)) = self.caches.image_cache.borrow_mut().get_mut(&model) {
            if *stamp < self.epochs.geometry_epoch
                && self.category_cache_valid(*stamp, super::CACHE_CATEGORY_IMAGE, |h| {
                    self.affects_image_cache(h)
                })
            {
                *stamp = self.epochs.geometry_epoch;
            }
        }
        let mut states = std::mem::take(&mut self.raster_refresh.viewport_rasters);
        self.patch_image_lists(self.epochs.geometry_epoch, handles, |old, new| {
            for (viewport, state) in &mut states {
                if state.source.as_ptr() != old || state.cancel.is_some() {
                    continue;
                }
                // A direct image edited on a sheet needs a new crop.
                if !viewport.is_null()
                    && new.iter().any(|m| {
                        m.entity.is_some_and(|h| {
                            handles.contains(&h)
                                && matches!(
                                    self.session.document.get_entity(h),
                                    Some(EntityType::RasterImage(_))
                                )
                        })
                    })
                {
                    continue;
                }
                if let Some(display) = &mut state.display {
                    self.splice_fresh_images(display, handles);
                }
                state.source = Arc::downgrade(new);
            }
        });
        self.raster_refresh.viewport_rasters = states;
    }

    pub(super) fn apply_viewport_rasters(&mut self, done: Vec<ViewportDone>) -> usize {
        if done.is_empty() {
            return 0;
        }
        let views = self.raster_views();
        let mut taken = 0;
        for result in done {
            let Some(state) = self
                .raster_refresh
                .viewport_rasters
                .get_mut(&result.viewport)
            else {
                continue;
            };
            if state
                .cancel
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &result.cancel))
            {
                state.cancel = None;
                // The camera can move between dispatch and the next settle tick.
                let current = views.iter().find(|view| view.handle == result.viewport);
                if current.is_none_or(|view| {
                    state.scale.stale(
                        view.world_per_pixel,
                        view.bounds,
                        &self.session.current_layout,
                    )
                }) {
                    state.scale = RasterScale::default();
                    continue;
                }
                state.display = Some(result.images);
                taken += 1;
            }
        }
        taken
    }
}

#[test]
fn a_reseed_patches_an_idle_model_list_but_cannot_hide_a_new_image() {
    use crate::media::region_decoder::PatternDecoder;
    use document::entities::Viewport;
    use document::types::Vector3;

    PatternDecoder::install();
    let image = |x| {
        EntityType::RasterImage(RasterImage::new(
            "idle-view-64x32.pattern",
            Vector3::new(x, 0., 0.),
            64.,
            32.,
        ))
    };
    let mut scene = Scene::new();
    let h = scene.add_entity(image(0.));
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut vp = Viewport::new();
    vp.width = 120.;
    vp.height = 80.;
    vp.view_height = 40.;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(vp)));
    scene.set_current_layout("Model".into());
    scene.rebuild_derived_caches();
    let model = scene.model_space_block_handle();
    let original = scene.images_arc();
    assert_eq!(original.len(), 1);
    let epoch = scene.epochs.geometry_epoch;
    scene.set_current_layout("Sheet".into());
    scene.session.active_viewport = Some(viewport);
    scene.zoom_active_viewport(1., None);
    assert_ne!(epoch, scene.epochs.geometry_epoch);
    let fresh = Arc::new(vec![128; original[0].pixels.len()]);
    scene.models.images.get_mut(&h).unwrap().pixels = Arc::clone(&fresh);
    scene.patch_reseed_images(&[h]);
    {
        let cache = scene.caches.image_cache.borrow();
        let (stamp, list) = &cache[&model];
        assert_eq!(*stamp, scene.epochs.geometry_epoch);
        assert!(Arc::ptr_eq(&list[0].pixels, &fresh));
        assert!(!Arc::ptr_eq(&original[0].pixels, &fresh));
    }

    scene.set_current_layout("Model".into());
    scene.add_entity(image(80.));
    scene.patch_reseed_images(&[h]);
    assert_eq!(scene.images_arc().len(), 2);
}
