use crate::io::test_support::*;
use super::*;
use document::entities::{Dimension, DimensionLinear};
use document::tables::TextStyle;
use document::types::Vector3;

#[test]
fn save_batch_preserves_captured_contents_and_matches_eager_writer_output() {
    let (mut live, handle) = batch_dimension_document(0.0);
    let captured = live.clone();
    let expected = prepare_document_for_save(captured.clone(), document::DxfVersion::AC1027);
    live.remove_entity(handle);
    drop(live); // Closing or editing the tab cannot alter the captured copy.
    let (context, actual) =
        prepare_save_batch(vec![(7, captured, document::DxfVersion::AC1027)])
            .next()
            .unwrap();
    assert_eq!(context, 7);
    assert!(actual.get_entity(handle).is_some());
    for ext in ["dxf", "dwg"] {
        assert_eq!(
            ocs_save::serialize_document(&actual, ext).unwrap(),
            ocs_save::serialize_document(&expected, ext).unwrap(),
            "{ext} output changed"
        );
    }
}

// The live document must never observe the save preparation: version
// stamp, style sync and dimension baking all happen on the clone only.
#[test]
fn prepare_stamps_version_and_leaves_live_document_untouched() {
    let mut doc = Document::new();
    doc.version = document::DxfVersion::AC1027;
    let prepared = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
    assert_eq!(prepared.version, document::DxfVersion::AC1032);
    assert_eq!(doc.version, document::DxfVersion::AC1027);
}

// The current text style marker must resolve from its name to the table
// entry's handle on the prepared clone (the DWG header stores a handle),
// while the live document keeps its previous marker.
#[test]
fn prepare_syncs_current_style_markers() {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    let mut style = TextStyle::new("ANNOT");
    style.handle = doc.allocate_handle();
    let style_handle = style.handle;
    doc.text_styles.add(style).unwrap();
    doc.header.current_text_style_name = "ANNOT".to_string();
    let live_handle = doc.header.current_text_style_handle;
    let prepared = prepare_document_for_save(doc.clone(), doc.version);
    assert_eq!(prepared.header.current_text_style_handle, style_handle);
    assert_eq!(doc.header.current_text_style_handle, live_handle);
}

/// One definition with no body members, or with an ATTDEF in its body.
fn define(doc: &mut Document, name: &str, attribute_tag: Option<&str>) {
    let mut record = document::tables::BlockRecord::new(name);
    record.handle = doc.allocate_handle();
    doc.block_records.add(record).unwrap();
    let owner = doc.block_records.get(name).unwrap().handle;
    let mut marker = document::entities::Block::new(name, Vector3::ZERO);
    marker.common.handle = doc.allocate_handle();
    marker.common.owner_handle = owner;
    doc.add_entity(EntityType::Block(Box::new(marker))).unwrap();
    if let Some(tag) = attribute_tag {
        let mut attdef = document::entities::AttributeDefinition::new(
            tag.into(),
            "Prompt".into(),
            "".into(),
        );
        attdef.common.handle = doc.allocate_handle();
        attdef.common.owner_handle = owner;
        doc.add_entity(EntityType::AttributeDefinition(Box::new(attdef)))
            .unwrap();
    }
    let mut end = document::entities::BlockEnd::new();
    end.common.handle = doc.allocate_handle();
    end.common.owner_handle = owner;
    doc.add_entity(EntityType::BlockEnd(end)).unwrap();
}

fn marker(prepared: &Document, name: &str) -> bool {
    prepared
        .block_records
        .get(name)
        .unwrap()
        .flags
        .has_attributes
}

// The marker a DXF file writes for a definition comes from the record, so
// preparation puts each record in line with its own body — in both
// directions — and leaves the live document as it found it.
#[test]
fn prepare_takes_the_attribute_marker_from_each_definition_body() {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    define(&mut doc, "TAGGED", Some("TAG"));
    define(&mut doc, "PLAIN", None);
    doc.block_records
        .get_mut("TAGGED")
        .unwrap()
        .flags
        .has_attributes = false;
    doc.block_records
        .get_mut("PLAIN")
        .unwrap()
        .flags
        .has_attributes = true;
    let version = doc.version;
    let prepared = prepare_document_for_save(doc.clone(), version);
    assert!(
        marker(&prepared, "TAGGED"),
        "a body that declares an attribute marks the record"
    );
    assert!(
        !marker(&prepared, "PLAIN"),
        "a body without one leaves the record unmarked"
    );
    assert!(
        doc.block_records.get("PLAIN").unwrap().flags.has_attributes,
        "the live document keeps the marker it had"
    );
}

// An external reference's body is not this drawing's to describe: the save
// copy strips what resolving it merged in, so the marker its own file said
// has to survive preparation rather than be read off an empty body.
#[test]
fn prepare_leaves_an_external_reference_marker_alone() {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    let mut record = document::tables::BlockRecord::new("XREFED");
    record.handle = doc.allocate_handle();
    record.flags.is_xref = true;
    record.flags.has_attributes = true;
    doc.block_records.add(record).unwrap();
    let mut overlay = document::tables::BlockRecord::new("OVERLAYED");
    overlay.handle = doc.allocate_handle();
    overlay.flags.is_xref_overlay = true;
    overlay.flags.has_attributes = true;
    doc.block_records.add(overlay).unwrap();
    let version = doc.version;
    let prepared = prepare_document_for_save(doc, version);
    assert!(
        marker(&prepared, "XREFED"),
        "the reference keeps the marker its file declared"
    );
    assert!(
        marker(&prepared, "OVERLAYED"),
        "the overlay keeps the marker its file declared"
    );
}

// The whole point of the split: the inline fallback (`save_to_bytes`) and
// the worker route (`prepare_document_for_save` → `ocs_save` on the
// worker) must produce identical bytes for the same input.
/// S5: DXF R14 and older have no `$HYPERLINKBASE`; R2000 DXF keeps it.
#[test]
fn dxf_r14_loses_the_hyperlink_base_but_r2000_keeps_it() {
    let info = document::document::SummaryInfo {
        hyperlink_base: "C:/docs".into(),
        ..Default::default()
    };
    assert_eq!(
        drawing_properties_lost_on_save(&info, "", document::DxfVersion::AC1014, true),
        1
    );
    assert_eq!(
        drawing_properties_lost_on_save(&info, "", document::DxfVersion::AC1015, true),
        0
    );
}

/// S5: DWG R2000 stores the header copy of the hyperlink base, so it is
/// lost only when that copy is empty; DWG R14 stores neither.
#[test]
fn dwg_r2000_keeps_the_hyperlink_base_when_the_header_holds_it() {
    use document::DxfVersion::{AC1014, AC1015};
    let mut info = document::document::SummaryInfo {
        hyperlink_base: "C:/docs".into(),
        ..Default::default()
    };
    assert_eq!(
        drawing_properties_lost_on_save(&info, "C:/docs", AC1015, false),
        0
    );
    assert_eq!(drawing_properties_lost_on_save(&info, "", AC1015, false), 1);
    assert_eq!(
        drawing_properties_lost_on_save(&info, "C:/docs", AC1014, false),
        1
    );
    info.hyperlink_base.clear();
    assert_eq!(
        drawing_properties_lost_on_save(&info, "D:/base", AC1015, false),
        0
    );
    assert_eq!(
        drawing_properties_lost_on_save(&info, "D:/base", AC1014, true),
        1
    );
    assert_eq!(drawing_properties_lost_on_save(&info, "", AC1014, true), 0);
}

/// A shared *D picture is stored in the dimension's local XY plane.
/// Opening it puts the line in XZ exactly once, including the offset.
/// Saving must put only the copy back into local coordinates (#5433).
#[test]
fn shared_dimension_picture_round_trips_through_its_plane_once() {
    use document::entities::Line;
    use document::tables::BlockRecord;

    let mut doc = Document::new();
    let mut block = BlockRecord::new("*D1");
    block.handle = doc.allocate_handle();
    let mut line = Line::from_coords(10.0, 34.0, 0.0, 80.0, 34.0, 0.0);
    line.common.owner_handle = block.handle;
    doc.block_records.add(block).unwrap();
    let handle = doc.add_entity(EntityType::Line(line)).unwrap();

    let world = |x, z| Vector3::new(x, 0.0, z);
    let mut dim = DimensionLinear::new(world(10.0, 20.0), world(80.0, 20.0));
    dim.definition_point = world(80.0, 40.0);
    dim.base.definition_point = dim.definition_point;
    dim.base.normal = Vector3::new(0.0, -1.0, 0.0);
    dim.base.insertion_point = Vector3::new(0.0, 6.0, 0.0);
    dim.base.block_name = "*D1".into();
    for _ in 0..2 {
        doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim.clone()))))
            .unwrap();
    }

    let check = |drawing: &Document, start: Vector3, end: Vector3| {
        let Some(EntityType::Line(line)) = drawing.get_entity(handle) else {
            panic!("missing dimension line");
        };
        assert_eq!(line.start, start);
        assert_eq!(line.end, end);
        let mut owners = 0;
        for entity in drawing.entities() {
            if let EntityType::Dimension(d) = entity {
                assert_eq!(d.base().block_name, "*D1");
                assert_eq!(d.base().insertion_point, Vector3::ZERO);
                owners += 1;
            }
        }
        assert_eq!(owners, 2);
    };
    normalize_block_origins(&mut doc);
    check(&doc, world(10.0, 40.0), world(80.0, 40.0));

    let mut saved = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
    check(&doc, world(10.0, 40.0), world(80.0, 40.0));
    check(
        &saved,
        Vector3::new(10.0, 40.0, 0.0),
        Vector3::new(80.0, 40.0, 0.0),
    );
    normalize_block_origins(&mut saved);
    check(&saved, world(10.0, 40.0), world(80.0, 40.0));
}

#[test]
fn save_to_bytes_equals_prepare_then_shared_serialize() {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    let mut dim =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dim.base.common.handle = doc.allocate_handle();
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
        .unwrap();
    for ext in ["dwg", "dxf"] {
        let inline = save_to_bytes(&doc, ext, document::DxfVersion::AC1032).expect("inline");
        let prepared = prepare_document_for_save(doc.clone(), document::DxfVersion::AC1032);
        let shared = ocs_save::serialize_document(&prepared, ext).expect("shared");
        assert_eq!(
            inline, shared,
            "inline and shared serialize diverge for {ext}"
        );
    }
}

#[test]
fn a_drawing_of_an_unknown_release_is_saved_in_the_current_one() {
    // An R2.x DXF, as TQS still exports its drawings.
    let source = [
        "0", "SECTION", "2", "HEADER", "9", "$ACADVER", "1", "AC1002", "0", "ENDSEC",
        "0", "SECTION", "2", "ENTITIES", "0", "LINE", "8", "0", "10", "0.0", "20", "0.0",
        "11", "10.0", "21", "0.0", "0", "ENDSEC", "0", "EOF",
    ]
    .join("\n");
    let doc = load_bytes("old.dxf", source.as_bytes().to_vec()).expect("load");
    assert_eq!(doc.version, document::DxfVersion::Unknown);
    let dxf = save_to_bytes(&doc, "dxf", doc.version).expect("dxf");
    let text = String::from_utf8_lossy(&dxf);
    assert!(text.contains("AC1032"), "header version not written");
    assert!(!text.contains("UNKNOWN"), "unknown version written");
    save_to_bytes(&doc, "dwg", doc.version).expect("dwg");
}
