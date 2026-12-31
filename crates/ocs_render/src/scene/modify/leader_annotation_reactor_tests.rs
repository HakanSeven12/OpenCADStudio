use super::*;

fn add_pair(scene: &mut Scene) -> (Handle, Handle) {
    let leader = scene.add_entity(EntityType::Leader(Box::default()));
    let annotation = scene.add_entity(EntityType::MText(Box::new(
        document::entities::MText::with_value(
            "note",
            document::types::Vector3::new(10.0, 5.0, 0.0),
        ),
    )));
    (leader, annotation)
}

#[test]
fn linking_adds_annotation_reactor_exactly_once() {
    let mut scene = Scene::new();
    let (leader, annotation) = add_pair(&mut scene);
    assert!(scene.link_leader_annotation(leader, annotation));
    assert!(scene.link_leader_annotation(leader, annotation));

    let Some(EntityType::Leader(value)) = scene.session.document.get_entity(leader) else {
        panic!("leader missing");
    };
    assert_eq!(value.annotation_handle, annotation);
    let reactors = &scene
        .session.document
        .get_entity(annotation)
        .unwrap()
        .common()
        .reactors;
    assert_eq!(reactors.iter().filter(|&&h| h == leader).count(), 1);
}

#[test]
fn copy_pair_remaps_annotation_reactor() {
    let mut scene = Scene::new();
    let (leader, annotation) = add_pair(&mut scene);
    assert!(scene.link_leader_annotation(leader, annotation));
    let copies = scene.copy_entities(
        &[leader, annotation],
        &EntityTransform::Translate(glam::DVec3::new(20.0, 0.0, 0.0)),
    );
    assert_eq!(copies.len(), 2);
    assert_ne!(copies[0], leader);
    assert_ne!(copies[1], annotation);
    let Some(EntityType::Leader(value)) = scene.session.document.get_entity(copies[0]) else {
        panic!("copied leader missing");
    };
    assert_eq!(value.annotation_handle, copies[1]);
    let reactors = &scene
        .session.document
        .get_entity(copies[1])
        .unwrap()
        .common()
        .reactors;
    assert_eq!(reactors.iter().filter(|&&h| h == copies[0]).count(), 1);
    assert!(!reactors.contains(&leader));
    assert!(scene
        .session.document
        .get_entity(annotation)
        .unwrap()
        .common()
        .reactors
        .contains(&leader));
}

#[test]
fn linking_new_pair_preserves_absent_undo_before_images() {
    let mut scene = Scene::new();
    scene.begin_undo_recording();
    let (leader, annotation) = add_pair(&mut scene);
    assert!(scene.link_leader_annotation(leader, annotation));
    let recording = scene.session.take_undo_recording().unwrap();
    assert!(matches!(recording.before.get(&leader), Some(None)));
    assert!(matches!(recording.before.get(&annotation), Some(None)));
    assert!(scene
        .session.document
        .get_entity(annotation)
        .unwrap()
        .common()
        .reactors
        .contains(&leader));
}
