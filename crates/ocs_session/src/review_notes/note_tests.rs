use super::*;
use document::entities::{AttributeEntity, Insert};
use document::types::{DxfVersion, Vector3};
use document::{Document, EntityType};
use std::io::Cursor;

fn tagged(doc: &Document, name: &str) -> bool {
    let record = doc.block_records.get(name).unwrap();
    doc.object_xdata(record.handle)
        .and_then(|data| data.get_record(APP_NAME))
        .is_some()
}

fn attribute<'a>(insert: &'a Insert, tag: &str) -> &'a AttributeEntity {
    insert.attributes.iter().find(|a| a.tag == tag).unwrap()
}

/// A document with one committed note, as a command would leave it.
fn with_note(comment: &str) -> (Document, document::Handle) {
    let mut doc = Document::new();
    ensure_note_layer(&mut doc);
    ensure_note_block(&mut doc);
    let note = new_note(&doc, Vector3::new(5.0, 5.0, 0.0), 2.0, comment);
    let handle = doc.add_entity(EntityType::Insert(Box::new(note))).unwrap();
    crate::attributes::adopt_attributes(&mut doc, handle);
    (doc, handle)
}

fn note_of(doc: &Document, handle: document::Handle) -> &Insert {
    match doc.get_entity(handle) {
        Some(EntityType::Insert(insert)) => insert,
        _ => panic!("no note insert"),
    }
}

#[test]
fn ensure_note_block_creates_a_tagged_block() {
    let mut doc = Document::new();
    assert_eq!(ensure_note_block(&mut doc), BLOCK_NAME);
    let (_, name) = note_block(&doc).unwrap();
    assert_eq!(name, BLOCK_NAME);
    assert!(tagged(&doc, BLOCK_NAME));
    assert!(doc.app_ids.contains(APP_NAME));
    let definitions: Vec<_> = doc
        .entities_in_block(BLOCK_NAME)
        .filter_map(|e| match e {
            EntityType::AttributeDefinition(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(definitions.len(), 2);
    let comment = definitions.iter().find(|d| d.tag == TAG_COMMENT).unwrap();
    assert!(comment.flags.invisible);
    assert!(comment.is_multiline);
    // Readable beside the marker when ATTDISP shows them.
    assert_eq!(comment.prompt, TAG_COMMENT);
    assert_eq!(comment.height, 0.15);
    assert_eq!(comment.insertion_point, Vector3::new(1.2, 1.0, 0.0));
    let status = definitions.iter().find(|d| d.tag == TAG_STATUS).unwrap();
    assert!(status.flags.invisible);
    assert!(!status.is_multiline);
    assert_eq!(status.default_value, "OPEN");
}

#[test]
fn ensure_note_block_twice_makes_one_block() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let before = doc.block_records.len();
    assert_eq!(ensure_note_block(&mut doc), BLOCK_NAME);
    assert_eq!(doc.block_records.len(), before);
}

#[test]
fn untagged_block_of_the_same_name_is_not_taken_over() {
    let mut doc = Document::new();
    ocs_model::entities::doc_edit::define_block_raw_doc(
        &mut doc,
        BLOCK_NAME,
        Vector3::new(0.0, 0.0, 0.0),
        &[],
    );
    assert_eq!(ensure_note_block(&mut doc), "REVIEWNOTE2");
    assert!(!tagged(&doc, BLOCK_NAME));
    assert!(tagged(&doc, "REVIEWNOTE2"));
    assert_eq!(note_block(&doc).unwrap().1, "REVIEWNOTE2");
}

#[test]
fn renamed_block_is_still_found() {
    let (mut doc, handle) = with_note("A, 2026-12-17:\nx");
    doc.block_records.rename(BLOCK_NAME, "MYNOTE").unwrap();
    if let Some(EntityType::Insert(insert)) = doc.get_entity_mut(handle) {
        insert.block_name = "MYNOTE".into();
    }
    assert_eq!(note_block(&doc).unwrap().1, "MYNOTE");
    assert!(is_note(&doc, note_of(&doc, handle)));
}

#[test]
fn an_insert_of_another_block_is_not_a_note() {
    let (mut doc, _) = with_note("x");
    ocs_model::entities::doc_edit::define_block_raw_doc(
        &mut doc,
        "OTHER",
        Vector3::new(0.0, 0.0, 0.0),
        &[],
    );
    assert!(!is_note(
        &doc,
        &Insert::new("OTHER", Vector3::new(0.0, 0.0, 0.0))
    ));
    assert!(!is_note(
        &Document::new(),
        &Insert::new(BLOCK_NAME, Vector3::new(0.0, 0.0, 0.0))
    ));
}

#[test]
fn ensure_note_layer_makes_a_layer_that_does_not_plot() {
    let mut doc = Document::new();
    ensure_note_layer(&mut doc);
    assert!(!doc.layers.get(LAYER_NAME).unwrap().is_plottable);
    // A user's later choice is kept.
    doc.layers.get_mut(LAYER_NAME).unwrap().is_plottable = true;
    ensure_note_layer(&mut doc);
    assert!(doc.layers.get(LAYER_NAME).unwrap().is_plottable);
}

#[test]
fn new_note_has_both_attributes() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let note = new_note(&doc, Vector3::new(5.0, 5.0, 0.0), 2.0, "A, 2026-12-17:\nx");
    assert_eq!(note.common.layer, LAYER_NAME);
    assert_eq!(note.block_name, BLOCK_NAME);
    assert_eq!(
        (note.x_scale(), note.y_scale(), note.z_scale()),
        (2.0, 2.0, 2.0)
    );
    assert_eq!(note.insert_point, Vector3::new(5.0, 5.0, 0.0));
    assert_eq!(note.attributes.len(), 2);
    assert!(attribute(&note, TAG_COMMENT).flags.invisible);
    // On the note layer, so the layer hides them with ATTDISP on too.
    assert!(note.attributes.iter().all(|a| a.common.layer == LAYER_NAME));
    assert_eq!(note_comment(&note), "A, 2026-12-17:\nx");
    assert_eq!(note_status(&note), NoteStatus::Open);
}

#[test]
fn status_reads_case_and_unknown_values() {
    assert_eq!(
        NoteStatus::from_attribute("resolved "),
        NoteStatus::Resolved
    );
    assert_eq!(NoteStatus::from_attribute("RESOLVED"), NoteStatus::Resolved);
    assert_eq!(NoteStatus::from_attribute("done"), NoteStatus::Open);
    assert_eq!(NoteStatus::from_attribute(""), NoteStatus::Open);
    assert_eq!(NoteStatus::Resolved.as_attribute(), "RESOLVED");
    assert_eq!(NoteStatus::Open.as_attribute(), "OPEN");
}

#[test]
fn set_note_status_writes_the_attribute() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let mut note = new_note(&doc, Vector3::new(0.0, 0.0, 0.0), 1.0, "x");
    set_note_status(&mut note, NoteStatus::Resolved);
    assert_eq!(attribute(&note, TAG_STATUS).value, "RESOLVED");
    assert_eq!(note_status(&note), NoteStatus::Resolved);
}

#[test]
fn set_note_comment_writes_value_and_embedded_mtext() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let mut note = new_note(&doc, Vector3::new(0.0, 0.0, 0.0), 1.0, "first");
    set_note_comment(&mut note, "a\\b\nc");
    let comment = attribute(&note, TAG_COMMENT);
    // Both hold the coded text: a DWG before 2018 keeps only `value`, and it
    // must read back as typed.
    assert_eq!(comment.value, "a\\\\b\\Pc");
    assert_eq!(comment.embedded_mtext.as_ref().unwrap().value, "a\\\\b\\Pc");
    assert_eq!(note_comment(&note), "a\\b\nc");
}

fn check_note(doc: &Document, comment: &str) {
    let (_, name) = note_block(doc).expect("tagged block kept");
    assert!(!doc.layers.get(LAYER_NAME).unwrap().is_plottable);
    let note = doc
        .entities()
        .find_map(|e| match e {
            EntityType::Insert(i) if i.block_name == name => Some(i),
            _ => None,
        })
        .expect("note kept");
    assert!(is_note(doc, note));
    assert_eq!(note_comment(note), comment);
    assert_eq!(note_status(note), NoteStatus::Resolved);
    let attr = attribute(note, TAG_COMMENT);
    assert!(attr.flags.invisible);
    assert!(attr.is_multiline || attr.embedded_mtext.is_some());
    assert!(attribute(note, TAG_STATUS).flags.invisible);
}

#[test]
fn note_round_trips_through_dwg_2018_and_dxf() {
    let comment = "Reviewer, 2026-12-17:\nC:\\temp {x}\n\nDrafter, 2026-12-18:\nDone.";
    let (mut doc, handle) = with_note(comment);
    if let Some(EntityType::Insert(insert)) = doc.get_entity_mut(handle) {
        set_note_status(insert, NoteStatus::Resolved);
    }
    doc.version = DxfVersion::AC1032;
    let dwg = document::DwgWriter::write_to_vec(&doc).unwrap();
    check_note(
        &document::DwgReader::from_stream(Cursor::new(dwg))
            .read()
            .unwrap(),
        comment,
    );
    for version in [DxfVersion::AC1032, DxfVersion::AC1027] {
        doc.version = version;
        let dxf = document::DxfWriter::new(&doc).write_to_vec().unwrap();
        let read = document::DxfReader::from_reader(Cursor::new(dxf))
            .unwrap()
            .read()
            .unwrap();
        check_note(&read, comment);
    }
}

/// A reply is added to the stored text, so another program's codes in the
/// earlier entries stay as they are.
#[test]
fn a_reply_keeps_the_codes_of_earlier_entries() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let mut note = new_note(&doc, Vector3::new(0.0, 0.0, 0.0), 1.0, "x");
    let coded = "Reviewer, 2026-12-17:\\P{\\C1;red} at 90\\U+00B0";
    for comment in note.attributes.iter_mut().filter(|a| a.tag == TAG_COMMENT) {
        comment.value = coded.into();
        comment.embedded_mtext.as_mut().unwrap().value = coded.into();
    }
    append_note_entry(&mut note, "Drafter", "2026-12-18", "C:\\done\n");
    let expected = format!("{coded}\\P\\PDrafter, 2026-12-18:\\PC:\\\\done");
    let comment = attribute(&note, TAG_COMMENT);
    assert_eq!(comment.value, expected);
    assert_eq!(comment.embedded_mtext.as_ref().unwrap().value, expected);
    let entries = thread::parse(&note_comment(&note));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].body, "C:\\done");
}

#[test]
fn a_reply_to_an_empty_note_has_no_leading_break() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let mut note = new_note(&doc, Vector3::new(0.0, 0.0, 0.0), 1.0, "");
    append_note_entry(&mut note, "A", "2026-12-17", "x");
    assert_eq!(attribute(&note, TAG_COMMENT).value, "A, 2026-12-17:\\Px");
}

#[test]
fn set_note_size_scales_the_note_and_its_attributes_in_place() {
    let (doc, handle) = with_note("A, 2026-12-17:\nx");
    let before = note_of(&doc, handle).clone();
    let mut note = before.clone();
    set_note_size(&mut note, 6.0);
    assert!(same_size(note_size(&note), 6.0));
    assert!((note.insert_point - before.insert_point).length() < 1e-9);
    for (new, old) in note.attributes.iter().zip(&before.attributes) {
        assert!((new.height / old.height - 3.0).abs() < 1e-9);
    }
    assert_eq!(note_comment(&note), note_comment(&before));
}

#[test]
fn a_mirrored_note_keeps_its_mirror_when_resized() {
    let mut doc = Document::new();
    ensure_note_block(&mut doc);
    let mut note = new_note(&doc, Vector3::new(5.0, 5.0, 0.0), 2.0, "x");
    note.set_x_scale(-2.0);
    set_note_size(&mut note, 6.0);
    assert!((note.x_scale() + 6.0).abs() < 1e-9);
    assert!((note.y_scale() - 6.0).abs() < 1e-9);
}

#[test]
fn space_note_size_is_the_most_common_size_then_the_newest() {
    let (mut doc, first) = with_note("x");
    let space = note_of(&doc, first).common.owner_handle;
    assert_eq!(space_note_size(&doc, space), Some(2.0));
    let mut add = |size: f64| {
        let note = new_note(&doc, Vector3::new(0.0, 0.0, 0.0), size, "x");
        doc.add_entity(EntityType::Insert(Box::new(note))).unwrap();
        space_note_size(&doc, space)
    };
    assert_eq!(add(3.0), Some(3.0), "as many: the newest");
    assert_eq!(add(2.0), Some(2.0), "the most notes");
    assert_eq!(add(5.0), Some(2.0), "the most notes, not the newest");
    assert_eq!(space_note_size(&doc, document::Handle::NULL), None);
}

#[test]
fn a_size_that_no_marker_can_have_changes_nothing() {
    let (mut doc, handle) = with_note("x");
    let before = note_of(&doc, handle).clone();
    for bad in [0.0, -1.0] {
        let mut note = before.clone();
        set_note_size(&mut note, bad);
        assert_eq!(note, before, "{bad}");
    }
    // A damaged file can hold one. The next note does not take it.
    if let Some(EntityType::Insert(note)) = doc.get_entity_mut(handle) {
        note.set_x_scale(f64::INFINITY);
        assert!(note.x_scale().is_infinite());
    }
    assert_eq!(space_note_size(&doc, before.common.owner_handle), None);
}

#[test]
fn same_size_allows_only_a_rounding_error_at_any_scale() {
    assert!(same_size(1e6, 1e6 + 1e-4));
    assert!(!same_size(1e6, 1e6 + 1.0));
    assert!(!same_size(1e-6, 2e-6));
}
