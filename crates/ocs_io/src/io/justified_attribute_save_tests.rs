use super::*;
use document::entities::{
    AttributeDefinition, AttributeEntity, Insert,
    HorizontalAlignment as HA, VerticalAlignment as VA,
};
use document::types::Vector3;

fn centred(a: &mut AttributeEntity, at: Vector3) {
    a.horizontal_alignment = HA::Center;
    a.vertical_alignment = VA::Middle;
    a.height = 2.5;
    a.insertion_point = at;
    a.alignment_point = at;
}

/// Finding 162: a middle-centre attribute made with its insertion point
/// at the alignment point is saved with a baseline start left of and
/// below the alignment point; the alignment point stays.
#[test]
fn save_fills_the_insertion_point_of_a_centred_attribute_left_at_its_alignment() {
    let mut doc = Document::new();
    let at = Vector3::new(10.0, 20.0, 0.0);
    let mut insert = Insert::new("PANEL", Vector3::new(0.0, 0.0, 0.0));
    let mut stale = AttributeEntity::new("IDX".into(), "12".into());
    centred(&mut stale, at);
    let mut kept = AttributeEntity::new("POWER".into(), "600".into());
    centred(&mut kept, at);
    kept.insertion_point = Vector3::new(7.0, 19.0, 0.0);
    insert.attributes.push(stale);
    insert.attributes.push(kept);
    doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let mut def = AttributeDefinition::new("IDX".into(), "Index".into(), "0".into());
    def.horizontal_alignment = HA::Center;
    def.vertical_alignment = VA::Middle;
    def.height = 2.5;
    def.insertion_point = at;
    def.alignment_point = at;
    doc.add_entity(EntityType::AttributeDefinition(Box::new(def))).unwrap();

    let saved = prepare_document_for_save(doc, document::DxfVersion::AC1032);
    let insert = saved
        .entities()
        .find_map(|e| match e {
            EntityType::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .expect("insert");
    let idx = &insert.attributes[0];
    assert_eq!(idx.alignment_point, at, "the alignment point stays");
    assert!(
        idx.insertion_point.x < at.x - 0.5 && idx.insertion_point.y < at.y - 0.5,
        "the baseline start is left of and below the centre, got {:?}",
        idx.insertion_point
    );
    assert_eq!(
        insert.attributes[1].insertion_point,
        Vector3::new(7.0, 19.0, 0.0),
        "a computed insertion point is kept"
    );
    let def = saved
        .entities()
        .find_map(|e| match e {
            EntityType::AttributeDefinition(d) => Some(d.clone()),
            _ => None,
        })
        .expect("attdef");
    assert!(def.insertion_point.x < at.x - 0.5, "ATTDEF too: {:?}", def.insertion_point);
}

/// A new annotative text is saved with a start at each of its scales, as
/// far from its point as its letters reach there.
#[test]
fn save_starts_a_centred_annotative_text_at_every_scale() {
    use crate::entities::annotative::{create_annotation_context, ensure_scale_object};
    use document::entities::{Text, TextHorizontalAlignment};
    use document::objects::{ObjectContextKind, ObjectType, Scale};
    let mut doc = Document::new();
    let small = ensure_scale_object(&mut doc, &Scale::new("1:10", 1.0, 10.0));
    let large = ensure_scale_object(&mut doc, &Scale::new("1:100", 1.0, 100.0));
    let at = Vector3::new(100.0, 0.0, 0.0);
    let mut text = Text::with_value("ABCD", at).with_height(25.0);
    text.horizontal_alignment = TextHorizontalAlignment::Center;
    text.alignment_point = Some(at);
    let text = doc.add_entity(EntityType::Text(Box::new(text))).unwrap();
    for scale in [small, large] {
        assert!(create_annotation_context(&mut doc, text, scale));
    }

    let saved = prepare_document_for_save(doc, document::DxfVersion::AC1032);
    let Some(EntityType::Text(text)) = saved.get_entity(text) else {
        panic!("the text is saved");
    };
    let half = at.x - text.insertion_point.x;
    assert!(half > 25.0, "four letters 25 high: {half}");
    for (scale, times) in [(small, 1.0), (large, 10.0)] {
        let start = saved.objects.values().find_map(|object| match object {
            ObjectType::ObjectContextData(leaf) if leaf.scale == scale => match &leaf.kind {
                ObjectContextKind::Text { insertion, .. } => Some(insertion.x),
                _ => None,
            },
            _ => None,
        });
        let start = start.expect("the text at the scale");
        assert!(
            (at.x - start - half * times).abs() < 1e-6,
            "{times}: {start}, {half}"
        );
    }
}

/// #3845: the desktop save (`save_as_version`, on a thread of its own as
/// the editor's save worker) writes the baseline start of a centred ATTRIB,
/// ATTDEF and TEXT made with the alignment point in both, measured with
/// the font of the attribute's own style; the alignment point stays.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn desktop_save_writes_the_baseline_start_of_centred_text_and_attributes() {
    use document::entities::{
        Block, Text, TextHorizontalAlignment as THA, TextVerticalAlignment as TVA,
    };
    let mut doc = Document::new();
    let mut style = document::tables::TextStyle::new("Labels");
    style.font_file = "arial.ttf".to_owned();
    style.handle = doc.allocate_handle();
    doc.text_styles.add(style).unwrap();
    let style = crate::entities::text_support::resolve_text_style("Labels", &doc);

    let mut record = document::tables::BlockRecord::new("CABINET");
    record.handle = doc.allocate_handle();
    doc.block_records.add(record).unwrap();
    let owner = doc.block_records.get("CABINET").unwrap().handle;
    let mut marker = Block::new("CABINET", Vector3::ZERO);
    marker.common.handle = doc.allocate_handle();
    marker.common.owner_handle = owner;
    doc.add_entity(EntityType::Block(Box::new(marker))).unwrap();
    let centre = Vector3::new(0.0, 200.0, 0.0);
    let mut def = AttributeDefinition::new("CAB".into(), "Cabinet".into(), String::new());
    def.horizontal_alignment = HA::Center;
    def.vertical_alignment = VA::Middle;
    def.height = 60.0;
    def.text_style = "Labels".into();
    def.insertion_point = centre;
    def.alignment_point = centre;
    def.common.handle = doc.allocate_handle();
    def.common.owner_handle = owner;
    let expected_def = crate::entities::attribute::definition_text_start_in(&def, &style);
    doc.add_entity(EntityType::AttributeDefinition(Box::new(def)))
        .unwrap();

    let at = Vector3::new(30000.0, 29710.0, 0.0);
    let mut insert = Insert::new("CABINET", Vector3::new(30000.0, 29510.0, 0.0));
    let mut value = AttributeEntity::new("CAB".into(), "CAB 3.1".into());
    centred(&mut value, at);
    value.height = 60.0;
    value.text_style = "Labels".into();
    let expected_value = crate::entities::attribute::attribute_text_start_in(&value, &style);
    insert.attributes.push(value);
    doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();

    let mut text = Text::with_value("Symbol", at).with_height(60.0);
    text.style = "Labels".into();
    text.horizontal_alignment = THA::Center;
    text.vertical_alignment = TVA::Middle;
    text.alignment_point = Some(at);
    doc.add_entity(EntityType::Text(Box::new(text))).unwrap();

    assert!(
        expected_value.x < at.x - 50.0,
        "a 7-letter value is wide: {expected_value:?}"
    );
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("cabinet.dwg");
    let to_save = doc.clone();
    let saving = path.clone();
    std::thread::spawn(move || {
        save_as_version(&to_save, &saving, document::DxfVersion::AC1032).unwrap()
    })
    .join()
    .unwrap();

    let saved = load_file(&path).unwrap();
    let near = |a: Vector3, b: Vector3| (a - b).length() < 1e-6;
    let insert = saved
        .entities()
        .find_map(|e| match e {
            EntityType::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .expect("insert");
    let value = &insert.attributes[0];
    assert!(
        near(value.alignment_point, at),
        "the alignment point stays: {value:?}"
    );
    assert!(
        near(value.insertion_point, expected_value),
        "ATTRIB starts at {:?}, measured in its style's font {:?}",
        value.insertion_point,
        expected_value
    );
    let def = saved
        .entities()
        .find_map(|e| match e {
            EntityType::AttributeDefinition(d) => Some(d.clone()),
            _ => None,
        })
        .expect("attdef");
    assert!(
        near(def.insertion_point, expected_def),
        "ATTDEF starts at {:?}, expected {:?}",
        def.insertion_point,
        expected_def
    );
    let text = saved
        .entities()
        .find_map(|e| match e {
            EntityType::Text(t) => Some(t.clone()),
            _ => None,
        })
        .expect("text");
    assert!(
        text.insertion_point.x < at.x - 50.0 && text.insertion_point.y < at.y - 10.0,
        "TEXT starts left of and below its centre: {:?}",
        text.insertion_point
    );
    assert!(
        near(text.alignment_point.unwrap(), at),
        "the TEXT alignment point stays"
    );
}
