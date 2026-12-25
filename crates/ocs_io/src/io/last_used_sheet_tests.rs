//! A drawing file gives its `*Paper_Space` block to the sheet used last. That is
//! where other programs open the drawing: they do not read `CTAB`.

use super::{save_to_bytes, set_saved_active_layout};
use document::entities::Line;
use document::objects::ObjectType;
use document::{Document, DwgReader, DxfReader, DxfVersion, EntityType, Handle};

/// Three sheets with one, two and three lines.
fn three_sheets() -> Document {
    let mut doc = Document::new();
    doc.add_layout("Second").unwrap();
    doc.add_layout("Third").unwrap();
    for (sheet, lines) in SHEETS {
        for y in 0..lines {
            let line = Line::from_coords(0.0, y as f64, 0.0, 10.0, y as f64, 0.0);
            doc.add_entity_to_layout(EntityType::Line(line), sheet).unwrap();
        }
    }
    doc
}

const SHEETS: [(&str, usize); 3] = [("Layout1", 1), ("Second", 2), ("Third", 3)];

const FORMATS: [(&str, DxfVersion); 6] = [
    ("dwg", DxfVersion::AC1015),
    ("dwg", DxfVersion::AC1018),
    ("dwg", DxfVersion::AC1021),
    ("dwg", DxfVersion::AC1032),
    ("dxf", DxfVersion::AC1015),
    ("dxf", DxfVersion::AC1032),
];

fn reopened(doc: &Document, ext: &str, version: DxfVersion) -> Document {
    let bytes = std::io::Cursor::new(save_to_bytes(doc, ext, version).unwrap());
    if ext == "dwg" {
        DwgReader::from_stream(bytes).read().unwrap()
    } else {
        DxfReader::from_reader(bytes).unwrap().read().unwrap()
    }
}

fn block_of(doc: &Document, sheet: &str) -> Handle {
    let found = doc.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == sheet => Some(layout.block_record),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no sheet {sheet}"))
}

/// The sheet `*Paper_Space` draws, which the header has to name too.
fn sheet_used_last(doc: &Document) -> &'static str {
    let block = doc.block_records.get("*Paper_Space").expect("a *Paper_Space").handle;
    assert_eq!(doc.header.paper_space_block_handle, block);
    let sheet = SHEETS.iter().find(|(sheet, _)| block_of(doc, sheet) == block);
    sheet.expect("*Paper_Space draws a sheet").0
}

fn lines_on(doc: &Document, sheet: &str) -> usize {
    let block = block_of(doc, sheet);
    let on_sheet = |entity: &&EntityType| entity.common().owner_handle == block;
    doc.entities().filter(on_sheet).filter(|e| matches!(e, EntityType::Line(_))).count()
}

#[test]
fn paper_space_goes_to_the_sheet_the_drawing_is_left_on() {
    let mut doc = three_sheets();
    doc.header.show_model_space = false;
    for (left_on, _) in SHEETS {
        set_saved_active_layout(&mut doc, left_on);
        for (ext, version) in FORMATS {
            let saved = reopened(&doc, ext, version);
            assert_eq!(sheet_used_last(&saved), left_on, "{ext} {version:?}");
            for (sheet, lines) in SHEETS {
                assert_eq!(lines_on(&saved, sheet), lines, "{sheet}, {ext} {version:?}");
            }
        }
    }
    assert_eq!(sheet_used_last(&doc), "Layout1", "the open drawing is left alone");
}

/// A drawing from a file writes what it did not change as it was read. What
/// was on the sheet used last then does not say where it is, and has to when
/// another sheet takes over.
#[test]
fn a_drawing_from_a_file_can_be_left_on_another_sheet() {
    let mut doc = three_sheets();
    doc.header.show_model_space = false;
    for (ext, version) in FORMATS {
        set_saved_active_layout(&mut doc, "Second");
        let mut opened = reopened(&doc, ext, version);
        for (left_on, _) in SHEETS {
            set_saved_active_layout(&mut opened, left_on);
            let saved = reopened(&opened, ext, version);
            assert_eq!(sheet_used_last(&saved), left_on, "{ext} {version:?}");
            for (sheet, lines) in SHEETS {
                assert_eq!(lines_on(&saved, sheet), lines, "{sheet} left on {left_on}, {ext} {version:?}");
            }
        }
    }
}

/// Left in the Model tab, the drawing keeps the sheet used before it.
#[test]
fn a_drawing_left_in_model_keeps_its_last_sheet() {
    let mut doc = three_sheets();
    doc.header.show_model_space = true;
    set_saved_active_layout(&mut doc, "Model");
    doc.header.paper_space_block_handle = block_of(&doc, "Second");
    for (ext, version) in FORMATS {
        let saved = reopened(&doc, ext, version);
        assert!(saved.header.show_model_space);
        assert_eq!(sheet_used_last(&saved), "Second", "{ext} {version:?}");
    }
}

/// Deletes a sheet the way the program does, which leaves the header as it is.
fn delete(doc: &mut Document, sheet: &str) {
    let block = block_of(doc, sheet);
    let on_sheet = |entity: &&EntityType| entity.common().owner_handle == block;
    let inside: Vec<Handle> = doc.entities().filter(on_sheet).map(|e| e.common().handle).collect();
    for handle in inside {
        doc.remove_entity(handle);
    }
    doc.objects.retain(|_, object| {
        !matches!(object, ObjectType::Layout(layout) if layout.block_record == block)
    });
    let dictionary = doc.header.acad_layout_dict_handle;
    if let Some(ObjectType::Dictionary(names)) = doc.objects.get_mut(&dictionary) {
        names.entries.retain(|(name, _)| name != sheet);
    }
    let name = doc.block_records.iter().find(|r| r.handle == block).unwrap().name.clone();
    doc.block_records.remove(&name);
}

/// A file needs the block: without it other programs do not open the drawing.
#[test]
fn a_deleted_sheet_leaves_paper_space_to_another() {
    let mut doc = three_sheets();
    delete(&mut doc, "Layout1");
    set_saved_active_layout(&mut doc, "Model");
    for (ext, version) in FORMATS {
        let saved = reopened(&doc, ext, version);
        assert_eq!(saved.header.paper_space_block_handle, block_of(&saved, "Second"), "{ext} {version:?}");
        let record = saved.block_records.get("*Paper_Space").expect("a *Paper_Space");
        assert_eq!(record.handle, block_of(&saved, "Second"), "{ext} {version:?}");
        assert_eq!((lines_on(&saved, "Second"), lines_on(&saved, "Third")), (2, 3));
    }
    delete(&mut doc, "Second");
    delete(&mut doc, "Third");
    for (ext, version) in FORMATS {
        let saved = reopened(&doc, ext, version);
        let record = saved.block_records.get("*Paper_Space").expect("a *Paper_Space");
        assert_eq!(record.handle, block_of(&saved, "Layout1"), "{ext} {version:?}");
        assert_eq!(lines_on(&saved, "Layout1"), 0);
    }
}
