//! Drawing tests use a reduced preview of a deterministic image. Its
//! source pixels are available to the same worker as a tiled TIFF.
use super::{reduced_pixels, ImageModel};
use crate::media::region_decoder::PatternDecoder;
use crate::scene::{ReseedJob, Scene};
use document::entities::{Insert, RasterImage, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};
use std::sync::Arc;
use std::time::Duration;

fn image(name: &str) -> RasterImage {
    PatternDecoder::install();
    RasterImage::new(
        format!("{name}-1024x512.pattern").as_str(),
        Vector3::ZERO,
        1024.,
        512.,
    )
}

// Stand in for a decoder that reduced a large image to fit the display budget.
fn reduce(scene: &mut Scene) {
    scene.rebuild_derived_caches();
    assert_eq!(scene.models.images.len(), 1);
    let base = scene.models.images.values_mut().next().unwrap();
    let (pixels, w, h) = reduced_pixels(&base.pixels, 1024, 512, 32);
    (base.pixels, base.width, base.height) = (Arc::new(pixels), w as u32, h as u32);
}

fn viewport(
    scene: &mut Scene,
    x: f64,
    target: [f64; 2],
    height: f64,
    frozen: Vec<Handle>,
) -> Handle {
    let mut vp = Viewport::new();
    vp.center = Vector3::new(x, 0., 0.);
    vp.width = 64.;
    vp.height = 64.;
    vp.view_target = Vector3::new(target[0], target[1], 0.);
    vp.view_height = height;
    vp.frozen_layers = frozen;
    scene.add_entity(EntityType::Viewport(Box::new(vp)))
}

fn sheet(name: &str) -> (Scene, Handle, Handle) {
    let mut scene = Scene::new();
    scene.add_entity(EntityType::RasterImage(Box::new(image(name))));
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".to_string());
    let a = viewport(&mut scene, -48., [180., 256.], 64., vec![]);
    let b = viewport(&mut scene, 48., [720., 256.], 256., vec![]);
    reduce(&mut scene);
    (scene, a, b)
}

fn look(scene: &mut Scene, x: f32, y: f32, side: f32) {
    let r = side * 0.5;
    scene.zoom_to_window(glam::vec3(x - r, y - r, 0.), glam::vec3(x + r, y + r, 0.));
    scene.set_render_pixel_scale(200., 200.);
}

fn job(scene: &mut Scene) -> ReseedJob {
    let t = iced::time::Instant::now();
    scene.refresh_underlay_resolution(t);
    assert!(!scene.reseed_waits());
    scene.refresh_underlay_resolution(t + Duration::from_millis(200));
    scene
        .take_reseed_job()
        .expect("a settled view asks for detail")
}

fn settle(scene: &mut Scene) {
    let done = job(scene).render();
    assert!(scene.apply_reseed(done) > 0);
    assert!(!scene.underlay_resolution_stale());
}

fn images(scene: &Scene, h: Handle) -> Arc<Vec<ImageModel>> {
    scene.images_for_viewport(h, &scene.viewport_hidden_handles(h))
}

fn coverage(im: &ImageModel) -> ([f64; 4], f64) {
    let atlas = im.atlas.as_ref().expect("a detail crop");
    let r = atlas.r;
    (r, (r[2] - r[0]) * 1024. / atlas.region.0 as f64)
}

#[test]
fn distant_viewports_use_their_own_crop_and_physical_pixel_scale() {
    let (mut scene, a, b) = sheet("distant");
    look(&mut scene, 0., 0., 200.);
    let epoch = scene.epochs.geometry_epoch;
    settle(&mut scene);
    let near = images(&scene, a);
    let far = images(&scene, b);
    let (left, fine) = coverage(&near[0]);
    let (right, coarse) = coverage(&far[0]);
    assert!(left[2] < right[0], "{left:?} {right:?}");
    assert!(fine < coarse, "{fine} {coarse}");
    assert!(!Arc::ptr_eq(&near[0].pixels, &far[0].pixels));
    assert!(Arc::ptr_eq(&near, &images(&scene, a)));
    assert!(scene.models.images.values().all(|im| im.atlas.is_none()));
    scene.set_display_scale_factor(2.);
    assert!(scene.underlay_resolution_stale());
    settle(&mut scene);
    let (same, sharper) = coverage(&images(&scene, b)[0]);
    assert_eq!(same, right);
    assert!(sharper < coarse);
    assert_eq!(epoch, scene.epochs.geometry_epoch);
}

#[test]
fn a_new_step_or_layout_rejects_late_work() {
    let (mut scene, a, b) = sheet("late");
    look(&mut scene, 0., 0., 200.);
    let first = job(&mut scene).render();
    scene.set_display_scale_factor(2.);
    let second = job(&mut scene);
    assert_eq!(scene.apply_reseed(first), 0);
    assert!(images(&scene, a)[0].atlas.is_none());
    let latest = second.render();
    assert_eq!(scene.apply_reseed(latest), 2);
    assert!(images(&scene, b)[0].atlas.is_some());
    scene.set_display_scale_factor(1.);
    let old = job(&mut scene);
    scene.set_current_layout("Model".to_string());
    scene.refresh_underlay_resolution(iced::time::Instant::now());
    assert_eq!(scene.apply_reseed(old.render()), 0);
    assert!(scene.raster_refresh.viewport_rasters.is_empty());
}

#[test]
fn a_pan_drops_the_hidden_viewport_and_keeps_the_other_texture() {
    let (mut scene, a, b) = sheet("pan");
    look(&mut scene, 0., 0., 200.);
    settle(&mut scene);
    let before = images(&scene, a);
    look(&mut scene, -100., 0., 200.);
    scene.refresh_underlay_resolution(iced::time::Instant::now());
    assert!(Arc::ptr_eq(&before, &images(&scene, a)));
    assert!(!scene.raster_refresh.viewport_rasters.contains_key(&b));
    assert!(!scene.reseed_waits());
    look(&mut scene, 0., 0., 200.);
    settle(&mut scene);
    assert!(Arc::ptr_eq(&before, &images(&scene, a)));
    assert!(images(&scene, b)[0].atlas.is_some());
}

#[test]
fn wire_layer_keeps_the_raster_crop_but_not_after_its_placement_changes() {
    let mut scene = Scene::new();
    for layer in ["LINES", "PHOTO", "HOST", "OTHER"] {
        scene.ensure_layer(layer);
    }
    let mut raster = image("layer-crop");
    raster.common.layer = "PHOTO".into();
    scene.define_block_raw("TILE", Vector3::ZERO, vec![EntityType::RasterImage(Box::new(raster))]);
    let mut tile = Insert::new("TILE", Vector3::ZERO);
    tile.common.layer = "HOST".into();
    let mut line = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1., 1., 0.));
    line.common.layer = "LINES".into();
    scene.define_block_raw(
        "PLAN",
        Vector3::ZERO,
        vec![EntityType::Line(line), EntityType::Insert(Box::new(tile))],
    );
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("PLAN", Vector3::ZERO))));
    reduce(&mut scene);
    look(&mut scene, 180., 256., 64.);
    settle(&mut scene);
    let model = scene.images_arc();
    assert!(model[0].atlas.is_some());
    let frozen = [scene.session.document.layers.get("OTHER").unwrap().handle]
        .into_iter()
        .collect();
    let viewport = scene.images_for_viewport(Handle::NULL, &frozen);
    assert_eq!(viewport.len(), 1);
    for visible in [false, true] {
        scene.set_layers_visible(&["LINES".into()], visible);
        assert!(Arc::ptr_eq(&model, &scene.images_arc()));
        assert!(Arc::ptr_eq(
            &viewport,
            &scene.images_for_viewport(Handle::NULL, &frozen)
        ));
    }

    let counts = |scene: &Scene| {
        (
            scene.images_arc().len(),
            scene.images_for_viewport(Handle::NULL, &frozen).len(),
        )
    };
    // No frame between the two changes. The line must not make an older
    // list current again after the raster itself was hidden.
    scene.set_layers_visible(&["PHOTO".into()], false);
    scene.set_layers_visible(&["LINES".into()], false);
    assert_eq!(counts(&scene), (0, 0));
    scene.set_layers_visible(&["LINES".into(), "PHOTO".into()], true);
    assert_eq!(counts(&scene), (1, 1));

    // OFF on the INSERT keeps members on independent visible layers.
    // Freezing the same layer hides its entire subtree.
    scene.set_layers_visible(&["HOST".into()], false);
    assert_eq!(counts(&scene), (1, 1));
    let host = scene.session.document.layers.get_mut("HOST").unwrap();
    host.flags.off = false;
    host.flags.frozen = true;
    scene.invalidate_layer_visibility(&["HOST".into()]);
    scene.set_layers_visible(&["LINES".into()], false);
    assert_eq!(counts(&scene), (0, 0));
    scene
        .session
        .document
        .layers
        .get_mut("HOST")
        .unwrap()
        .flags
        .frozen = false;
    scene.invalidate_layer_visibility(&["HOST".into()]);
    assert_eq!(counts(&scene), (1, 1));
}

#[test]
fn nested_xrefs_use_the_placed_image_and_respect_frozen_layers() {
    let mut scene = Scene::new();
    let mut layer = document::tables::Layer::new("ORTHO");
    layer.handle = scene.session.document.allocate_handle();
    let frozen = layer.handle;
    scene.session.document.layers.add(layer).unwrap();
    let mut raster = image("nested");
    raster.common.layer = "ORTHO".to_owned();
    scene
        .define_block_from_owned_entities(
            vec![EntityType::RasterImage(Box::new(raster))],
            "INNER",
            glam::DVec3::ZERO,
        )
        .unwrap();
    let mut inner = Insert::new("INNER", Vector3::new(100., 50., 0.));
    inner.set_x_scale(2.);
    inner.set_y_scale(2.);
    scene
        .define_block_from_owned_entities(
            vec![EntityType::Insert(Box::new(inner))],
            "PARENT",
            glam::DVec3::ZERO,
        )
        .unwrap();
    for record in scene.session.document.block_records.iter_mut() {
        if record.name == "INNER" || record.name == "PARENT" {
            record.flags.is_xref = true;
            record.xref_path = format!("{}.dwg", record.name);
        }
    }
    for x in [5000., 9000.] {
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "PARENT",
            Vector3::new(x, 0., 0.),
        ))));
    }
    reduce(&mut scene);
    look(&mut scene, 5612., 562., 160.);
    settle(&mut scene);
    let model = scene.images_arc();
    assert_eq!(model.len(), 2);
    let sharp = model.iter().find(|m| m.atlas.is_some()).unwrap();
    let (region, _) = coverage(sharp);
    assert!(
        region[0] < 0.25 && region[2] > 0.25 && region[2] < 0.5,
        "{region:?}"
    );
    assert!(sharp.render_instance.is_none());
    assert_eq!(model.iter().filter(|m| m.atlas.is_some()).count(), 1);
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".to_string());
    let a = viewport(&mut scene, -48., [10636., 562.], 160., vec![]);
    let b = viewport(&mut scene, 48., [10636., 562.], 160., vec![frozen]);
    reduce(&mut scene);
    look(&mut scene, 0., 0., 200.);
    settle(&mut scene);
    let placed = images(&scene, a);
    let (region, _) = coverage(placed.iter().find(|m| m.atlas.is_some()).unwrap());
    assert!(
        region[0] < 0.75 && region[2] > 0.75 && region[0] > 0.5,
        "{region:?}"
    );
    assert!(images(&scene, b).is_empty());
}

#[test]
fn a_late_result_is_ignored_even_before_the_next_refresh_tick() {
    let (mut scene, a, _) = sheet("changed-before-tick");
    look(&mut scene, 0., 0., 200.);
    let old = job(&mut scene).render();
    scene.set_display_scale_factor(2.);
    assert_eq!(scene.apply_reseed(old), 0);
    assert!(images(&scene, a)[0].atlas.is_none());
    settle(&mut scene);
    assert!(images(&scene, a)[0].atlas.is_some());
}

#[test]
fn a_shared_pdf_and_two_independent_crops_settle_in_one_job() {
    use document::objects::{ObjectType, UnderlayDefinition};
    use printpdf::{Mm, PdfDocument, PdfPage, PdfSaveOptions};

    let (mut scene, a, b) = sheet("shared_pdf");
    scene.set_current_layout("Model".to_string());
    let mut pdf = PdfDocument::new("mixed rasters");
    pdf.pages.push(PdfPage::new(Mm(25.4), Mm(25.4), Vec::new()));
    let path = "memory://viewport-raster-shared.pdf";
    crate::scene::model::pdf_raster::register_source(
        path,
        Arc::new(pdf.save(&PdfSaveOptions::default(), &mut Vec::new())),
    );
    let definition = scene.session.document.allocate_handle();
    scene.session.document.objects.insert(
        definition,
        ObjectType::UnderlayDefinition(UnderlayDefinition::pdf(path, "1")),
    );
    let mut pdf = document::entities::Underlay::pdf();
    pdf.definition_handle = definition;
    let handle = scene.add_entity(EntityType::Underlay(Box::new(pdf)));
    scene.set_current_layout("Sheet".to_string());
    scene.rebuild_derived_caches();
    let raster = scene
        .models
        .images
        .iter_mut()
        .find(|(h, _)| **h != handle)
        .unwrap()
        .1;
    let (pixels, w, h) = reduced_pixels(&raster.pixels, 1024, 512, 32);
    (raster.pixels, raster.width, raster.height) = (Arc::new(pixels), w as u32, h as u32);
    look(&mut scene, 0., 0., 200.);
    settle(&mut scene);
    for vp in [a, b] {
        let shown = images(&scene, vp);
        let pdf = shown.iter().find(|im| im.entity == Some(handle)).unwrap();
        assert!(Arc::ptr_eq(
            &pdf.pixels,
            &scene.models.images[&handle].pixels
        ));
        assert!(shown
            .iter()
            .any(|im| im.entity != Some(handle) && im.atlas.is_some()));
    }
}

#[test]
fn a_twisted_viewport_crops_the_visible_half_in_its_own_axes() {
    let (mut scene, a, _) = sheet("twisted");
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(a) else {
        unreachable!()
    };
    vp.twist_angle = std::f64::consts::FRAC_PI_2;
    // The right edge of the sheet view runs through the left viewport.
    look(&mut scene, -118., 0., 140.);
    let views = scene.sheet_raster_views();
    assert_eq!(views.len(), 1);
    let [x0, y0, x1, y1] = views[0].bounds.unwrap();
    assert!((x1 - x0 - 64.).abs() < 0.01);
    assert!((16.0..48.0).contains(&(y1 - y0)));
}
