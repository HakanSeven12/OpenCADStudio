//! Test-only transport qualification, without the ocs_io/UI dependency graph.
use document::{
    objects::{Dictionary, ObjectType, XRecord, XRecordEntry},
    tables::BlockRecord,
    Document, Format, Handle,
};
use sha2::{Digest, Sha256};

#[test]
fn continuity_packet_xrecord_chunks_and_real_block_binding_survive_dwg_dxf() {
    let payload=serde_json::to_string(&serde_json::json!({"schema":1,"text":"Wand – verdieping één / 柱".repeat(60),"handles":["10000000000001","10000000000002"]})).unwrap();
    let mut chunks = vec![];
    let mut rest = payload.as_str();
    while !rest.is_empty() {
        let n = rest.floor_char_boundary(240.min(rest.len()));
        chunks.push(rest[..n].to_owned());
        rest = &rest[n..];
    }
    assert!(chunks.len() > 1);
    assert!(chunks.iter().all(|c| c.len() <= 240));
    let digest = Sha256::digest(payload.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut doc = Document::new();
    let root = doc.header.named_objects_dict_handle;
    assert!(matches!(
        doc.objects.get(&root),
        Some(ObjectType::Dictionary(_))
    ));
    let dictionary = doc.allocate_handle();
    let mut d = Dictionary::new();
    d.handle = dictionary;
    d.owner = root;
    doc.objects.insert(dictionary, ObjectType::Dictionary(d));
    let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&root) else {
        panic!("NOD")
    };
    d.add_entry("OPENAEC_IFC_XREF_CONTINUITY", dictionary);
    for (name, token) in [("IFC-A", "scope-A"), ("IFC-B", "scope-B")] {
        let mut block = BlockRecord::new(name);
        block.handle = doc.allocate_handle();
        block.flags.is_xref = true;
        block.xref_path = "house.ifc".into();
        let block_handle = block.handle;
        doc.block_records.add(block).unwrap();
        let mut record = XRecord::named(token);
        record.handle = doc.allocate_handle();
        record.owner = dictionary;
        record.entries = vec![
            XRecordEntry::int32(90, 1),
            XRecordEntry::handle(330, block_handle),
            XRecordEntry::string(1, token),
            XRecordEntry::int32(91, payload.len() as i32),
            XRecordEntry::int32(92, chunks.len() as i32),
            XRecordEntry::string(1, &digest),
        ];
        record
            .entries
            .extend(chunks.iter().map(|c| XRecordEntry::string(1, c)));
        record.synchronize_object_references();
        let handle = record.handle;
        doc.objects.insert(handle, ObjectType::XRecord(record));
        let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&dictionary) else {
            panic!("dictionary")
        };
        d.add_entry(token, handle);
        for _ in 0..2 {
            let mut insert = document::entities::Insert::new(name, document::types::Vector3::ZERO);
            insert.common.handle = doc.allocate_handle();
            doc.add_entity(document::EntityType::Insert(Box::new(insert)))
                .unwrap();
        }
    }
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty(), "{} {loss:?}", format.name());
        let (fresh, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty());
        let Some(ObjectType::Dictionary(root)) =
            fresh.objects.get(&fresh.header.named_objects_dict_handle)
        else {
            panic!("fresh NOD")
        };
        let Some(ObjectType::Dictionary(dictionary)) = fresh
            .objects
            .get(&root.get("OPENAEC_IFC_XREF_CONTINUITY").unwrap())
        else {
            panic!("fresh dictionary")
        };
        for (name, token) in [("IFC-A", "scope-A"), ("IFC-B", "scope-B")] {
            let handle = dictionary.get(token).unwrap();
            assert_ne!(handle, Handle::NULL);
            let Some(ObjectType::XRecord(record)) = fresh.objects.get(&handle) else {
                panic!("fresh packet")
            };
            let block = fresh.block_records.get(name).unwrap();
            assert_eq!(
                record.entries[1].value.as_handle(),
                Some(block.handle),
                "{} block binding",
                format.name()
            );
            assert_eq!(record.entries[2].value.as_string(), Some(token));
            assert_eq!(record.entries[3].value.as_i32(), Some(payload.len() as i32));
            assert_eq!(record.entries[4].value.as_i32(), Some(chunks.len() as i32));
            assert_eq!(record.entries[5].value.as_string(), Some(digest.as_str()));
            let joined = record.entries[6..]
                .iter()
                .map(|e| {
                    assert_eq!(e.code, 1);
                    e.value.as_string().unwrap()
                })
                .collect::<String>();
            assert_eq!(
                joined.as_bytes(),
                payload.as_bytes(),
                "{} exact UTF-8 bytes",
                format.name()
            );
        }
    }
}
