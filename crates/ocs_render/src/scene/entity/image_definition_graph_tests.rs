use super::*;
use document::entities::RasterImage;
use document::objects::ObjectType;

fn image(path: &str) -> EntityType {
    EntityType::RasterImage(Box::new(RasterImage::with_size(
        path,
        document::types::Vector3::ZERO,
        4.0,
        4.0,
        40.0,
        40.0,
    )))
}

fn raster(scene: &Scene, handle: Handle) -> &RasterImage {
    let Some(EntityType::RasterImage(image)) = scene.session.document.get_entity(handle) else {
        panic!("expected image {handle:?}");
    };
    image
}

fn assert_reactor(scene: &Scene, handle: Handle, definition: Handle) -> Handle {
    let image = raster(scene, handle);
    assert_eq!(image.definition_handle, Some(definition));
    let reactor_handle = image.definition_reactor_handle.expect("image reactor link");
    let Some(ObjectType::ImageDefinitionReactor(reactor)) =
        scene.session.document.objects.get(&reactor_handle)
    else {
        panic!("missing image reactor");
    };
    assert_eq!(reactor.handle, reactor_handle);
    assert_eq!(reactor.owner, handle);
    assert_eq!(reactor.image_handle, handle);
    let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
        panic!("missing image definition");
    };
    assert!(def.reactors.contains(&reactor_handle));
    reactor_handle
}

#[test]
fn attach_same_file_shares_registered_definition_and_owns_reactors() {
    let mut scene = Scene::new();
    let first = scene.add_entity(image("shared.png"));
    let second = scene.add_entity(image("shared.png"));
    let definitions: Vec<_> = scene
        .session.document
        .objects
        .iter()
        .filter_map(|(h, o)| {
            if let ObjectType::ImageDefinition(def) = o {
                Some((*h, def))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(definitions.len(), 1, "one definition per file");
    let (definition, def) = definitions[0];
    let root = scene.session.document.header.named_objects_dict_handle;
    let Some(ObjectType::Dictionary(root)) = scene.session.document.objects.get(&root) else {
        panic!("missing named object dictionary");
    };
    let dictionary = root.get("ACAD_IMAGE_DICT").expect("image dictionary entry");
    let Some(ObjectType::Dictionary(entries)) = scene.session.document.objects.get(&dictionary) else {
        panic!("missing image dictionary");
    };
    assert_eq!(
        entries.owner,
        scene.session.document.header.named_objects_dict_handle
    );
    assert_eq!(entries.get("shared"), Some(definition));
    assert_eq!(def.owner, dictionary);
    assert!(def.reactors.contains(&dictionary));
    assert_ne!(
        assert_reactor(&scene, first, definition),
        assert_reactor(&scene, second, definition)
    );
    assert_eq!(def.reactors.len(), 3);
}

#[test]
fn copy_shares_definition_with_fresh_owned_reactor() {
    let mut scene = Scene::new();
    let source = scene.add_entity(image("shared.png"));
    scene.begin_undo_recording();
    let copies = scene.copy_entities(
        &[source],
        &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
            20.0, 0.0, 0.0,
        )),
    );
    assert_eq!(copies.len(), 1);
    let copy = copies[0];
    assert_ne!(
        raster(&scene, copy).definition_reactor_handle,
        raster(&scene, source).definition_reactor_handle
    );
    let definition = raster(&scene, source)
        .definition_handle
        .expect("source definition");
    let source_reactor = assert_reactor(&scene, source, definition);
    let copy_reactor = assert_reactor(&scene, copy, definition);
    let recording = scene.session.take_undo_recording().expect("undo recording");
    assert!(!recording.is_poisoned());
    let (_, objects, _, _, _) = recording.into_recorded_images();
    assert!(objects
        .iter()
        .any(|(h, before)| *h == copy_reactor && before.is_none()));
    let before = objects
        .iter()
        .find(|(h, _)| *h == definition)
        .expect("shared definition before-image");
    let Some(ObjectType::ImageDefinition(def)) = &before.1 else {
        panic!("missing definition before-image");
    };
    assert!(def.reactors.contains(&source_reactor));
    assert!(!def.reactors.contains(&copy_reactor));
}

#[test]
fn erase_image_copy_removes_only_its_owned_reactor() {
    let mut scene = Scene::new();
    let source = scene.add_entity(image("shared.png"));
    let copy = scene.copy_entities(
        &[source],
        &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
            20.0, 0.0, 0.0,
        )),
    )[0];
    let definition = raster(&scene, source).definition_handle.unwrap();
    let source_reactor = assert_reactor(&scene, source, definition);
    let copy_reactor = assert_reactor(&scene, copy, definition);

    scene.erase_entities(&[copy]);

    assert!(scene.session.document.get_entity(copy).is_none());
    assert!(!scene.session.document.objects.contains_key(&copy_reactor));
    assert_eq!(assert_reactor(&scene, source, definition), source_reactor);
    let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
        panic!("missing image definition");
    };
    assert!(!def.reactors.contains(&copy_reactor));
    assert!(def.reactors.contains(&def.owner));

    // Removing the final image keeps the definition and dictionary entry.
    let dictionary = def.owner;
    let source_image = scene.session.document.get_entity_arc(source).unwrap();
    scene.erase_entities(&[source]);
    assert!(!scene.session.document.objects.contains_key(&source_reactor));
    let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
        panic!("missing retained image definition");
    };
    assert_eq!(def.reactors, vec![dictionary]);
    let Some(ObjectType::Dictionary(entries)) = scene.session.document.objects.get(&dictionary) else {
        panic!("missing retained image dictionary");
    };
    assert_eq!(entries.get("shared"), Some(definition));

    assert_eq!(
        scene.restore_erased_entities(vec![source_image]),
        vec![source]
    );
    let restored_reactor = assert_reactor(&scene, source, definition);
    assert_ne!(restored_reactor, source_reactor);
}

#[test]
fn erase_image_copy_undo_restores_reactor_exactly_once() {
    let mut scene = Scene::new();
    let source = scene.add_entity(image("shared.png"));
    let copy = scene.copy_entities(
        &[source],
        &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
            20.0, 0.0, 0.0,
        )),
    )[0];
    let definition = raster(&scene, source).definition_handle.unwrap();
    let source_reactor = assert_reactor(&scene, source, definition);
    let copy_reactor = assert_reactor(&scene, copy, definition);
    scene.begin_undo_recording();
    scene.erase_entities(&[copy]);
    let recording = scene.session.take_undo_recording().expect("erase undo recording");
    assert!(!recording.is_poisoned());
    let (entities, objects, _, _, _) = recording.into_recorded_images();
    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0].0, copy);
    assert_eq!(
        objects.len(),
        2,
        "definition and owned reactor before-images"
    );
    assert!(objects.iter().any(|(h, before)| *h == copy_reactor
        && matches!(
            before, Some(ObjectType::ImageDefinitionReactor(r)) if r.owner == copy
        )));
    assert!(objects.iter().any(|(h, before)| *h == definition && matches!(
        before, Some(ObjectType::ImageDefinition(def)) if def.reactors.contains(&copy_reactor)
    )));
    let entities: Vec<_> = entities
        .into_iter()
        .map(|(h, before)| (h, before, scene.session.document.get_entity_arc(h)))
        .collect();
    let objects: Vec<_> = objects
        .into_iter()
        .map(|(h, before)| (h, before, scene.session.document.objects.get(&h).cloned()))
        .collect();

    for undo in [true, false, true] {
        // Match history replay: object images first, then entity images.
        for (h, before, after) in &objects {
            if let Some(object) = if undo { before } else { after } {
                scene.session.document.objects.insert(*h, object.clone());
            } else {
                scene.session.document.objects.remove(h);
            }
        }
        scene.apply_entity_delta(&entities, undo);
        assert_eq!(assert_reactor(&scene, source, definition), source_reactor);
        if undo {
            assert_eq!(assert_reactor(&scene, copy, definition), copy_reactor);
            let mut restored = scene.session.document.get_entity(copy).unwrap().clone();
            let object_count = scene.session.document.objects.len();
            scene.session.ensure_image_definition(&mut restored);
            scene.session.ensure_image_definition(&mut restored);
            assert_eq!(scene.session.document.objects.len(), object_count);
            let EntityType::RasterImage(restored) = restored else {
                panic!("expected restored image");
            };
            assert_eq!(restored.definition_reactor_handle, Some(copy_reactor));
        } else {
            assert!(scene.session.document.get_entity(copy).is_none());
            assert!(!scene.session.document.objects.contains_key(&copy_reactor));
        }
        let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition)
        else {
            panic!("missing image definition");
        };
        assert_eq!(
            def.reactors.iter().filter(|h| **h == copy_reactor).count(),
            usize::from(undo)
        );
    }
}
