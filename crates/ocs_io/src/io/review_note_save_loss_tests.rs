//! The review-note save warning against the DWG/DXF writer itself: it is
//! given for the targets that turn a conversation into one line, and for
//! no other.
use super::{load_bytes, review_note_losses_on_save, save_to_bytes};
use document::entities::Insert;
use document::types::Vector3;
use document::{Document, DxfVersion, EntityType};
use ocs_session::review_notes as notes;

const COMMENT: &str =
    "Reviewer, 2026-12-17:\nWall thickness at X:\\Projects\\Fred {A101}.\n\nDrafter, 2026-12-18:\nFixed.";

fn with_note() -> Document {
    let mut doc = Document::new();
    notes::ensure_note_layer(&mut doc);
    notes::ensure_note_block(&mut doc);
    let note = notes::new_note(&doc, Vector3::new(1.0, 2.0, 0.0), 1.0, COMMENT);
    let handle = doc.add_entity(EntityType::Insert(Box::new(note))).unwrap();
    ocs_session::attributes::adopt_attributes(&mut doc, handle);
    doc
}

fn read_back(doc: &Document, ext: &str, version: DxfVersion) -> Document {
    load_bytes(
        &format!("note.{ext}"),
        save_to_bytes(doc, ext, version).unwrap(),
    )
    .unwrap()
}

fn note(doc: &Document) -> &Insert {
    doc.entities()
        .find_map(|e| match e {
            EntityType::Insert(insert) if notes::is_note(doc, insert) => Some(insert),
            _ => None,
        })
        .expect("the note is kept")
}

const TARGETS: [DxfVersion; 7] = [
    DxfVersion::AC1014,
    DxfVersion::AC1015,
    DxfVersion::AC1018,
    DxfVersion::AC1021,
    DxfVersion::AC1024,
    DxfVersion::AC1027,
    DxfVersion::AC1032,
];

/// Every target keeps the whole conversation, line breaks included. The
/// warning is given exactly where the attribute stops being multiline: a
/// single-line attribute with line breaks in it is what other programs may
/// show on one line.
#[test]
fn the_warning_matches_what_the_writer_keeps() {
    let doc = with_note();
    for ext in ["dwg", "dxf"] {
        for version in TARGETS {
            let read = read_back(&doc, ext, version);
            let note = note(&read);
            assert_eq!(notes::note_comment(note), COMMENT, "{ext} {version:?}");
            let comment = note
                .attributes
                .iter()
                .find(|a| a.tag == notes::TAG_COMMENT)
                .unwrap();
            let multiline = comment.is_multiline && comment.embedded_mtext.is_some();
            let warning = review_note_losses_on_save(&doc, ext, version);
            assert_eq!(warning.is_some(), !multiline, "{ext} {version:?}");
        }
    }
}

/// A DWG or DWT keeps a multiline attribute at every version: before 2018
/// as one attribute per line plus an `ACAD_MLATT` record.
#[test]
fn dwg_and_dwt_are_never_warned() {
    for ext in ["dwg", "dwt"] {
        for version in TARGETS {
            assert!(
                review_note_losses_on_save(&with_note(), ext, version).is_none(),
                "{ext} {version:?}"
            );
        }
    }
}

#[test]
fn the_warning_counts_the_notes() {
    let mut doc = with_note();
    let second = notes::new_note(&doc, Vector3::new(9.0, 2.0, 0.0), 1.0, COMMENT);
    doc.add_entity(EntityType::Insert(Box::new(second))).unwrap();
    let warning = review_note_losses_on_save(&doc, "dxf", DxfVersion::AC1014).unwrap();
    // Fluent puts its arguments in bidi isolation marks.
    let plain = warning.replace(['\u{2068}', '\u{2069}'], "");
    assert!(plain.starts_with("2 "), "{warning}");
}

#[test]
fn no_warning_without_notes() {
    let mut doc = Document::new();
    assert!(review_note_losses_on_save(&doc, "dxf", DxfVersion::AC1014).is_none());
    // A note block with no note placed is nothing to lose either.
    notes::ensure_note_block(&mut doc);
    assert!(review_note_losses_on_save(&doc, "dxf", DxfVersion::AC1014).is_none());
}

#[test]
fn no_warning_for_other_formats() {
    assert!(review_note_losses_on_save(&with_note(), "pdf", DxfVersion::AC1014).is_none());
}
