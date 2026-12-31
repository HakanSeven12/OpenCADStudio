use super::*;

/// No extension dictionary may be referenced by more than one entity.
fn assert_no_shared_xdicts(doc: &document::Document) {
    use std::collections::HashMap;
    let mut owners: HashMap<document::Handle, usize> = HashMap::new();
    for entity in doc.entities() {
        if let Some(xd) = entity.common().xdictionary_handle {
            if !xd.is_null() {
                *owners.entry(xd).or_default() += 1;
            }
        }
    }
    let shared: Vec<_> = owners
        .iter()
        .filter(|(_, &n)| n > 1)
        .map(|(h, n)| format!("{h:?} x{n}"))
        .collect();
    assert!(
        shared.is_empty(),
        "shared extension dictionaries: {}",
        shared.join(", ")
    );
}

#[test]
fn clone_block_is_flagged_anonymous() {
    let mut scene = Scene::new();
    let line = scene
        .session.document
        .add_entity(document::EntityType::Line(document::entities::Line::new()))
        .unwrap();
    let subs = vec![scene.session.document.get_entity(line).unwrap().clone()];
    let name = scene
        .session
        .define_transformed_block(
            &subs,
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::ZERO),
        )
        .expect("clone block must be created");
    let record = scene.session.document.block_records.get(&name).unwrap();
    assert!(record.flags.anonymous);
}

/// Cloned sub-entities must not share the source's extension dictionary.
/// `define_transformed_block` clones each sub wholesale; without clearing
/// `xdictionary_handle` the clone claims the source's dictionary and
/// file validation reports "Extension dictionary <H> Cannot access".
#[test]
fn cloned_subs_do_not_share_source_xdict() {
    let mut scene = Scene::new();

    let dict_handle = scene.session.document.allocate_handle();
    let mut dict = document::objects::Dictionary::new();
    dict.handle = dict_handle;
    scene
        .session.document
        .objects
        .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

    let mut br = document::tables::BlockRecord::new("SRC");
    br.handle = scene.session.document.allocate_handle();
    scene.session.document.block_records.add(br).unwrap();
    let mut line = document::entities::Line::new();
    line.common.xdictionary_handle = Some(dict_handle);
    let src_handle = scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    scene
        .session.document
        .block_records
        .get_mut("SRC")
        .unwrap()
        .entity_handles
        .push(src_handle);

    let subs = vec![scene.session.document.get_entity(src_handle).unwrap().clone()];
    let name = scene
        .session
        .define_transformed_block(
            &subs,
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::ZERO),
        )
        .expect("clone block must be created");
    assert!(
        name.starts_with("*D"),
        "anonymous block expected, got {name}"
    );

    assert_no_shared_xdicts(&scene.session.document);
    // Source keeps its dictionary.
    match scene.session.document.get_entity(src_handle) {
        Some(e) => assert_eq!(
            e.common().xdictionary_handle,
            Some(dict_handle),
            "the source must keep its own dictionary"
        ),
        None => panic!("source entity missing"),
    }
    // Clones carry none.
    let owned = scene
        .session.document
        .block_records
        .get(&name)
        .unwrap()
        .entity_handles
        .clone();
    assert!(!owned.is_empty(), "clone block should own sub-entities");
    for h in &owned {
        match scene.session.document.get_entity(*h) {
            Some(e) => assert!(
                e.common().xdictionary_handle.is_none(),
                "cloned child {h:?} must not carry an extension dictionary"
            ),
            None => panic!("cloned child {h:?} missing"),
        }
    }
}
