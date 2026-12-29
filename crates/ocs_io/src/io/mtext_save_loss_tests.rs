//! The MTEXT save-loss table against the DWG/DXF writer itself: a warning is
//! given for exactly what a target really drops, and for nothing else.
use super::{load_bytes, mtext_losses_on_save, save_to_bytes, MTextTargetLoss};
use document::entities::{LineSpacingStyle, MText};
use document::types::{Color, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, DxfVersion, EntityType, Handle};

const TARGETS: [DxfVersion; 7] = [
    DxfVersion::AC1014,
    DxfVersion::AC1015,
    DxfVersion::AC1018,
    DxfVersion::AC1021,
    DxfVersion::AC1024,
    DxfVersion::AC1027,
    DxfVersion::AC1032,
];

/// One MTEXT carrying every feature the table knows about.
fn rich() -> (Document, Handle) {
    let mut text = MText::with_value("rich", Vector3::new(1., 2., 0.));
    text.height = 2.5;
    text.rectangle_width = 40.;
    text.column_data.column_type = 1;
    text.column_data.column_count = 2;
    text.column_data.width = 18.;
    text.column_data.gutter = 2.;
    text.rectangle_height = Some(30.);
    text.background_fill_flags = 1;
    text.background_scale = 2.;
    text.background_color = Color::Index(3);
    text.line_spacing_factor = 1.5;
    text.line_spacing_style = LineSpacingStyle::Exactly;
    let mut doc = Document::new();
    let handle = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
    (doc, handle)
}

fn mtext(doc: &Document, handle: Handle) -> &MText {
    match doc.get_entity(handle) {
        Some(EntityType::MText(t)) => t,
        _ => panic!("the MTEXT survives"),
    }
}

/// Whether the saved copy still holds this feature as written.
fn kept(loss: MTextTargetLoss, before: &MText, after: &MText) -> bool {
    match loss {
        MTextTargetLoss::Columns => before.column_data == after.column_data,
        MTextTargetLoss::BoxHeight => before.rectangle_height == after.rectangle_height,
        MTextTargetLoss::Background => {
            before.background_fill_flags == after.background_fill_flags
                && before.background_scale == after.background_scale
                && before.background_color == after.background_color
                && before.background_transparency == after.background_transparency
        }
        MTextTargetLoss::LineSpacing => {
            before.line_spacing_factor == after.line_spacing_factor
                && before.line_spacing_style == after.line_spacing_style
        }
    }
}

#[test]
fn the_warning_names_exactly_what_each_target_drops() {
    let (doc, handle) = rich();
    for version in TARGETS {
        for ext in ["dwg", "dxf"] {
            let bytes = save_to_bytes(&doc, ext, version).expect("save");
            let saved = load_bytes(&format!("loss.{ext}"), bytes).expect("load");
            let (before, after) = (mtext(&doc, handle), mtext(&saved, handle));
            let dropped: Vec<_> = MTextTargetLoss::ALL
                .into_iter()
                .filter(|loss| !kept(*loss, before, after))
                .map(|loss| (loss, 1))
                .collect();
            assert_eq!(
                mtext_losses_on_save(&doc, version, ext == "dxf"),
                dropped,
                "{ext} {version:?}"
            );
        }
    }
}

#[test]
fn plain_mtext_never_warns_on_any_target() {
    let mut doc = Document::new();
    let mut text = MText::with_value("plain", Vector3::new(1., 2., 0.));
    text.rotation = 0.5;
    text.rectangle_width = 40.;
    doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
    for version in TARGETS {
        for is_dxf in [false, true] {
            assert!(mtext_losses_on_save(&doc, version, is_dxf).is_empty());
        }
    }
}

/// Other readers wrap a text in one column at that column, whatever its box
/// says. One whose box alone was changed is written with the column it is drawn
/// with; one left as it was read goes out as it came.
#[test]
fn a_changed_text_is_saved_with_its_column_as_wide_as_it_is_drawn() {
    let mut text = MText::with_value("one column", Vector3::new(1., 2., 0.));
    text.height = 1.;
    text.rectangle_width = 40.;
    text.column_data.column_type = 2;
    text.column_data.column_count = 1;
    text.column_data.width = 25.;
    text.column_data.heights = vec![0.];
    let mut doc = Document::new();
    doc.version = DxfVersion::AC1032;
    let handle = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
    let saved_width = |doc: &Document| {
        let bytes = save_to_bytes(doc, "dwg", DxfVersion::AC1032).expect("save");
        let saved = load_bytes("column.dwg", bytes).expect("load");
        mtext(&saved, handle).column_data.width
    };
    assert_eq!(saved_width(&doc), 40.);

    // The file another program wrote, its column narrower than its box.
    let bytes = ocs_save::serialize_document(&doc, "dwg").expect("write");
    let mut read = load_bytes("column.dwg", bytes).expect("load");
    assert_eq!(mtext(&read, handle).column_data.width, 25.);
    assert_eq!(saved_width(&read), 25.);
    if let Some(EntityType::MText(t)) = read.get_entity_mut(handle) {
        t.rectangle_width = 30.;
    }
    assert_eq!(saved_width(&read), 30.);
}

/// So is the text of an attribute of several lines, in a block or on a reference.
#[test]
fn a_changed_attribute_is_saved_with_its_column_as_wide_as_its_box() {
    use document::entities::attribute_definition::MTextFlag;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};
    let mut text = MText::with_value("two\\Plines", Vector3::ZERO);
    text.rectangle_width = 40.;
    text.column_data.column_type = 2;
    text.column_data.column_count = 1;
    text.column_data.width = 25.;
    text.column_data.heights = vec![0.];
    let mut doc = Document::new();
    doc.version = DxfVersion::AC1032;
    let mut block = document::tables::BlockRecord::new("NOTE");
    block.handle = doc.allocate_handle();
    let mut definition = AttributeDefinition::new("NOTE".into(), String::new(), "two".into());
    definition.common.owner_handle = block.handle;
    doc.block_records.add(block).unwrap();
    definition.is_multiline = true;
    definition.mtext_flag = MTextFlag::MultiLine;
    definition.embedded_mtext = Some(Box::new(text));
    let mut insert = Insert::new("NOTE", Vector3::ZERO);
    insert.attributes.push(AttributeEntity::from_definition(&definition, None));
    let definition = doc.add_entity(EntityType::AttributeDefinition(Box::new(definition))).unwrap();
    let insert = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();

    let bytes = save_to_bytes(&doc, "dwg", DxfVersion::AC1032).expect("save");
    let saved = load_bytes("attribute.dwg", bytes).expect("load");
    let width = |text: &Option<Box<MText>>| text.as_ref().expect("its text").column_data.width;
    let Some(EntityType::AttributeDefinition(a)) = saved.get_entity(definition) else {
        panic!("the definition survives")
    };
    assert_eq!(width(&a.embedded_mtext), 40.);
    let Some(EntityType::Insert(insert)) = saved.get_entity(insert) else {
        panic!("the reference survives")
    };
    assert_eq!(width(&insert.attributes[0].embedded_mtext), 40.);
}

/// A file counts the columns of their own heights by those heights: a text
/// that was given none keeps its columns, each without a limit.
#[test]
fn columns_without_a_height_are_not_lost_when_saved() {
    for version in [DxfVersion::AC1027, DxfVersion::AC1032] {
        let mut text = MText::with_value("one\\Ntwo", Vector3::ZERO);
        text.column_data.column_type = 2;
        text.column_data.column_count = 2;
        text.column_data.width = 25.;
        let mut doc = Document::new();
        doc.version = version;
        let handle = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
        let bytes = save_to_bytes(&doc, "dwg", version).expect("save");
        let saved = load_bytes("columns.dwg", bytes).expect("load");
        let columns = &mtext(&saved, handle).column_data;
        assert_eq!((columns.column_count, &columns.heights[..]), (2, &[0., 0.][..]));
    }
}

/// The formats up to release 2013 keep the columns of a text beside it: what is
/// there gives way to the columns it has now, and goes when it has none.
#[test]
fn columns_changed_in_an_older_drawing_are_saved() {
    for ext in ["dwg", "dxf"] {
        let (doc, handle) = rich();
        let reopened = |doc: &Document| {
            let bytes = save_to_bytes(doc, ext, DxfVersion::AC1027).expect("save");
            load_bytes(&format!("columns.{ext}"), bytes).expect("load")
        };
        let mut read = reopened(&doc);
        assert_eq!(mtext(&read, handle).column_data.width, 18.);
        if let Some(EntityType::MText(t)) = read.get_entity_mut(handle) {
            t.column_data.width = 36.;
        }
        let mut read = reopened(&read);
        assert_eq!(mtext(&read, handle).column_data.width, 36., "{ext}");
        if let Some(EntityType::MText(t)) = read.get_entity_mut(handle) {
            t.column_data = Default::default();
        }
        assert_eq!(mtext(&reopened(&read), handle).column_data.column_type, 0, "{ext}");
    }
}

/// The record of a text set in two columns, 25 wide and 5 apart, as a release
/// 2013 drawing holds it. The first column names the text of the second one.
fn column_record(second: Option<Handle>) -> ExtendedDataRecord {
    use XDataValue::{Integer16 as I, Real as R};
    let name = |name: &str| XDataValue::String(format!("ACAD_MTEXT_{name}"));
    let mut record = ExtendedDataRecord::new("ACAD");
    record.values = vec![name("COLUMN_INFO_BEGIN"), I(75), I(2), I(79), I(0), I(76), I(2)];
    record.values.extend([I(78), I(0), I(48), R(25.), I(49), R(5.), I(50), I(2), R(3.), R(0.)]);
    record.values.push(name("COLUMN_INFO_END"));
    if let Some(second) = second {
        record.values.extend([name("COLUMNS_BEGIN"), I(47), I(2)]);
        record.values.extend([XDataValue::Handle(second), name("COLUMNS_END")]);
    }
    record
}

/// Up to release 2013 every column of a text is a text of its own, in its place:
/// its lines go through no further columns. They are saved as they came.
#[test]
fn the_columns_of_an_older_drawing_are_texts_of_their_own() {
    let mut doc = Document::new();
    doc.version = DxfVersion::AC1027;
    let mut add = |x: f64, second: Option<Handle>| {
        let mut text = MText::with_value("A\\PB\\PC", Vector3::new(x, 0., 0.));
        text.height = 1.;
        text.rectangle_width = 25.;
        text.common.extended_data.add_record(column_record(second));
        doc.add_entity(EntityType::MText(Box::new(text))).unwrap()
    };
    let second = add(30., None);
    let first = add(0., Some(second));
    // Nothing else holds the second column of this one.
    let whole = add(100., None);
    let column_types =
        |doc: &Document| [first, second, whole].map(|h| mtext(doc, h).column_data.column_type);

    let bytes = ocs_save::serialize_document(&doc, "dwg").expect("write");
    let read = load_bytes("columns.dwg", bytes).expect("load");
    assert_eq!(column_types(&read), [0, 0, 2]);
    let saved = |doc: &Document| {
        let bytes = save_to_bytes(doc, "dwg", DxfVersion::AC1027).expect("save");
        let mut reader = document::DwgReader::from_stream(std::io::Cursor::new(bytes));
        reader.read().expect("read")
    };
    assert_eq!(column_types(&saved(&read)), [2, 2, 2]);

    // Moved together, or written anew, they go on making one text.
    let edit = |doc: &mut Document, handle: Handle, change: &dyn Fn(&mut MText)| {
        if let Some(EntityType::MText(t)) = doc.get_entity_mut(handle) {
            change(t);
        }
    };
    let mut moved = read.clone();
    for handle in [first, second] {
        edit(&mut moved, handle, &|t| t.insertion_point.y += 7.);
    }
    edit(&mut moved, second, &|t| t.value = "D".into());
    assert_eq!(column_types(&saved(&moved)), [2, 2, 2]);

    // One that no longer stands in its place, has another size or columns of
    // its own leaves both as ordinary texts, and so does one that is erased.
    let mut apart = read.clone();
    edit(&mut apart, second, &|t| t.insertion_point.x += 7.);
    assert_eq!(column_types(&saved(&apart)), [0, 0, 2]);
    let mut resized = read.clone();
    edit(&mut resized, first, &|t| t.height = 2.);
    assert_eq!(column_types(&saved(&resized)), [0, 0, 2]);
    let mut set_again = read.clone();
    edit(&mut set_again, first, &|t| {
        t.column_data.column_type = 1;
        (t.column_data.column_count, t.column_data.width) = (3, 9.);
    });
    let set_again = saved(&set_again);
    assert_eq!(column_types(&set_again), [1, 0, 2]);
    assert_eq!(mtext(&set_again, first).column_data.column_count, 3);
    let mut erased = read.clone();
    erased.remove_entity(first);
    assert_eq!(mtext(&saved(&erased), second).column_data.column_type, 0);

    // A copy names the texts it was copied from; those stay as they are.
    let mut copied = read.clone();
    let copies = [first, second].map(|handle| {
        let mut text = mtext(&copied, handle).clone();
        text.common.handle = Handle::NULL;
        text.insertion_point.y += 50.;
        copied.add_entity(EntityType::MText(Box::new(text))).unwrap()
    });
    let copied = saved(&copied);
    assert_eq!(column_types(&copied), [2, 2, 2]);
    assert_eq!(copies.map(|h| mtext(&copied, h).column_data.column_type), [0, 0]);
}
