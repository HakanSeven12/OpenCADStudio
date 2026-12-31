use super::*;

#[test]
fn command_preview_visibility_does_not_regenerate_table_documents() {
    let mut scene = crate::scene::Scene::new();
    let mut table = document::entities::Table::new(document::types::Vector3::ZERO, 1, 1);
    table.set_cell_text(0, 0, "original");
    let handle = scene
        .session.document
        .add_entity(EntityType::Table(Box::new(table)))
        .unwrap();
    let before: Vec<_> = scene.session.document.entities().cloned().collect();
    scene.set_command_preview_hidden(&[handle]);
    assert_eq!(
        scene.session.document.entities().cloned().collect::<Vec<_>>(),
        before
    );
    scene.set_command_preview_hidden(&[]);
    assert_eq!(
        scene.session.document.entities().cloned().collect::<Vec<_>>(),
        before
    );
}

#[test]
fn picture_preview_omits_only_requested_members_without_changing_document() {
    let mut doc = Document::new();
    let mut block = document::tables::BlockRecord::new("CELL_PREVIEW");
    block.handle = doc.allocate_handle();
    let owner = block.handle;
    doc.block_records.add(block).unwrap();
    let mut handles = Vec::new();
    for y in [0.0, 10.0] {
        let mut line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, y, 0.0),
            document::types::Vector3::new(10.0, y, 0.0),
        );
        line.common.owner_handle = owner;
        handles.push(doc.add_entity(EntityType::Line(line)).unwrap());
    }
    let preview = BlockCache::build_for_block_excluding(
        &doc,
        "CELL_PREVIEW",
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
        &[handles[0]].into_iter().collect(),
    );
    assert_eq!(preview.defn("CELL_PREVIEW").unwrap().subs.len(), 1);
    let complete = BlockCache::build_for_block(
        &doc,
        "CELL_PREVIEW",
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    assert_eq!(complete.defn("CELL_PREVIEW").unwrap().subs.len(), 2);
    assert!(handles.iter().all(|h| doc.get_entity(*h).is_some()));
}
