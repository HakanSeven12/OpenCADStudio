use super::*;

/// A cross-document copy must not carry the source's extension dictionary:
/// the target document does not own that object, so sharing it leaves a
/// dangling reference. An extension dictionary is exclusively owned, and a
/// second claimant fails file validation with
/// "Extension dictionary <H> Cannot access".
#[test]
fn exported_clone_does_not_share_source_xdict() {
    let mut source = Scene::new();

    let dict_handle = source.session.document.allocate_handle();
    let mut dict = document::objects::Dictionary::new();
    dict.handle = dict_handle;
    source
        .session.document
        .objects
        .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

    let mut line = document::entities::Line::new();
    line.common.xdictionary_handle = Some(dict_handle);
    let src_handle = source
        .session.document
        .add_entity(document::EntityType::Line(line))
        .unwrap();

    let cloned = source.session.document.get_entity(src_handle).unwrap().clone();
    let mut target = Scene::new();
    let new_handle = target.add_entity_clone(cloned);
    assert!(!new_handle.is_null(), "clone must be added");

    // Source keeps its dictionary.
    match source.session.document.get_entity(src_handle) {
        Some(e) => assert_eq!(
            e.common().xdictionary_handle,
            Some(dict_handle),
            "the source must keep its own dictionary"
        ),
        None => panic!("source entity missing"),
    }
    // The copy carries none.
    match target.session.document.get_entity(new_handle) {
        Some(e) => assert!(
            e.common().xdictionary_handle.is_none(),
            "exported clone must not carry an extension dictionary"
        ),
        None => panic!("exported clone missing"),
    }
}
