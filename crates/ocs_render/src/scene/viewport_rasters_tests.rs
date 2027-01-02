use super::*;

#[test]
fn a_reseed_patches_an_idle_model_list_but_cannot_hide_a_new_image() {
    use crate::media::region_decoder::PatternDecoder;
    use document::entities::Viewport;
    use document::types::Vector3;

    PatternDecoder::install();
    let image = |x| {
        let raster = RasterImage::new("idle-view-64x32.pattern", Vector3::new(x, 0., 0.), 64., 32.);
        EntityType::RasterImage(raster.into())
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
        let (stamp, list) = &cache[&(model, 0)];
        assert_eq!(*stamp, scene.epochs.geometry_epoch);
        assert!(Arc::ptr_eq(&list[0].pixels, &fresh));
        assert!(!Arc::ptr_eq(&original[0].pixels, &fresh));
    }

    scene.set_current_layout("Model".into());
    scene.add_entity(image(80.));
    scene.patch_reseed_images(&[h]);
    assert_eq!(scene.images_arc().len(), 2);
}
