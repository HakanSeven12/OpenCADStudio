use crate::io::*;
use crate::io::test_support::*;
use document::entities::{Dimension, DimensionLinear};
use document::types::Vector3;
use document::entities::EntityType;
use document::Document;

#[test]
fn save_batch_prepares_only_the_next_snapshot_and_releases_pending_ones_on_drop() {
    let (first, first_handle) = batch_dimension_document(0.0);
    let (second, second_handle) = batch_dimension_document(20.0);
    let first_image = std::sync::Arc::downgrade(&first.get_entity_arc(first_handle).unwrap());
    let second_image =
        std::sync::Arc::downgrade(&second.get_entity_arc(second_handle).unwrap());
    let mut pending = prepare_save_batch(vec![
        ("first", first, document::DxfVersion::AC1027),
        ("second", second, document::DxfVersion::AC1032),
    ]);
    assert_eq!(first_image.strong_count(), 1);
    assert_eq!(second_image.strong_count(), 1);
    let (name, prepared) = pending.next().unwrap();
    assert_eq!(name, "first");
    assert_eq!(prepared.version, document::DxfVersion::AC1027);
    assert!(
        prepared.entities().count() > 1,
        "dimension geometry was baked"
    );
    assert_eq!(
        first_image.strong_count(),
        0,
        "the first dimension image was replaced"
    );
    assert_eq!(
        second_image.strong_count(),
        1,
        "the queued snapshot is still unprepared"
    );
    drop(prepared);
    drop(pending);
    assert_eq!(second_image.strong_count(), 0);
}

// A dimension without its anonymous geometry block must get one baked on
// the clone (the writer emits the *D block), with the group-10 definition
// point mirrored into `base` — while the live document keeps neither.
#[test]
fn prepare_bakes_missing_dimension_blocks() {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    let mut dim =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dim.definition_point = Vector3::new(5.0, 7.0, 0.0);
    dim.base.definition_point = Vector3::ZERO;
    dim.base.common.handle = doc.allocate_handle();
    let handle = dim.base.common.handle;
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
        .unwrap();

    let prepared = prepare_document_for_save(doc.clone(), doc.version);
    let Some(Dimension::Linear(linear)) =
        crate::entities::dimension::as_dimension(prepared.get_entity(handle).unwrap())
    else {
        panic!("dimension missing from prepared clone");
    };
    assert!(
        linear.base.block_name.starts_with("*D"),
        "anonymous dimension block not baked: {}",
        linear.base.block_name
    );
    assert!(prepared
        .block_records
        .get(&linear.base.block_name)
        .is_some());
    assert_eq!(linear.base.definition_point, linear.definition_point);

    // The live document is untouched: no block name, stale group-10.
    let Some(Dimension::Linear(live)) =
        crate::entities::dimension::as_dimension(doc.get_entity(handle).unwrap())
    else {
        panic!("dimension missing from live document");
    };
    assert!(live.base.block_name.is_empty());
    assert_eq!(live.base.definition_point, Vector3::ZERO);
}

/// #5902: the extension dictionary of an object erased after its drawing was
/// opened is not in the file saved next, whatever the reader had kept of it.
#[test]
fn a_file_holds_nothing_of_what_an_erased_object_owned() {
    use document::objects::{Dictionary, ObjectType, XRecord};
    let through = |scene: &crate::scene::Scene, ext: &str| {
        let saved = scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
        let bytes = save_to_bytes(&saved, ext, saved.version).unwrap();
        let mut opened = crate::scene::Scene::new();
        opened.session.document = load_bytes(&format!("drawing.{ext}"), bytes).unwrap();
        opened
    };
    let owned = |scene: &crate::scene::Scene| {
        let document = &scene.session.document;
        document
            .objects
            .values()
            .filter(|object| {
                matches!(object, ObjectType::Dictionary(d) if d.get("QA_OWNED").is_some())
                    || matches!(object, ObjectType::XRecord(r) if r.entries.len() == 1)
            })
            .count()
    };
    for ext in ["dwg", "dxf"] {
        let mut scene = crate::scene::Scene::new();
        let line = scene.add_entity(EntityType::Line(document::entities::Line::from_coords(
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
        )));
        let document = &mut scene.session.document;
        let (root, record) = (document.allocate_handle(), document.allocate_handle());
        let mut dictionary = Dictionary::new();
        dictionary.handle = root;
        dictionary.owner = line;
        dictionary.hard_owner = true;
        dictionary.entries.push(("QA_OWNED".into(), record));
        let mut data = XRecord::new();
        data.handle = record;
        data.owner = root;
        data.add_string(1, "ERASE_SENTINEL_42");
        document.objects.insert(root, ObjectType::Dictionary(dictionary));
        document.objects.insert(record, ObjectType::XRecord(data));
        document.get_entity_mut(line).unwrap().common_mut().xdictionary_handle = Some(root);

        let mut opened = through(&scene, ext);
        assert_eq!(owned(&opened), 2, "{ext}: both are in the first file");
        let line = opened.session.document.entities().find_map(|e| {
            matches!(e, EntityType::Line(_)).then(|| e.common().handle)
        });
        opened.erase_entities(&[line.expect("the line")]);
        assert_eq!(owned(&through(&opened, ext)), 0, "{ext}: neither is in the second");
    }
}
