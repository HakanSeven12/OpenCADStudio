//! Review notes: a reviewer's comments placed on the drawing as notes. A note
//! is an insert of a tagged block whose invisible attributes hold the
//! conversation as plain text and the open or resolved status, so other
//! programs show and keep it as ordinary block data.

pub mod thread;

use document::entities::attribute_definition::{HorizontalAlignment, MTextFlag, VerticalAlignment};
use document::entities::{AttributeDefinition, AttributeEntity, Insert, LwPolyline, MText};
use document::types::{Color, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};

/// The name a new note block gets; a rename keeps it a note block.
pub const BLOCK_NAME: &str = "REVIEWNOTE";
/// The registered application whose XData on a block definition marks it as
/// the note block.
pub const APP_NAME: &str = "OCSREVIEWNOTE";
pub const LAYER_NAME: &str = "REVIEW-NOTES";
pub const TAG_COMMENT: &str = "COMMENT";
pub const TAG_STATUS: &str = "STATUS";

/// The version of the note form, kept in the block definition's XData.
const FORM_VERSION: i16 = 1;
/// The text height of the attributes, in block units (the marker is 1 x 1).
const TEXT_HEIGHT: f64 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteStatus {
    Open,
    Resolved,
}

impl NoteStatus {
    /// Case and spaces do not count, as the value can be typed in another
    /// program; any other text reads as open.
    pub fn from_attribute(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("RESOLVED") {
            Self::Resolved
        } else {
            Self::Open
        }
    }

    pub fn as_attribute(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Resolved => "RESOLVED",
        }
    }
}

/// The record handle and name of the block definition tagged as the note block.
pub fn note_block(doc: &Document) -> Option<(Handle, String)> {
    doc.block_records
        .iter()
        .find(|record| {
            doc.object_xdata(record.handle)
                .and_then(|data| data.get_record(APP_NAME))
                .is_some()
        })
        .map(|record| (record.handle, record.name.clone()))
}

/// The note block's name, after it is defined when the drawing has none. A
/// block of the same name that is not tagged is someone else's and stays as
/// it is: the note block takes the next free name.
pub fn ensure_note_block(doc: &mut Document) -> String {
    if let Some((_, name)) = note_block(doc) {
        return name;
    }
    let name = free_block_name(doc);
    ocs_model::entities::doc_edit::define_block_raw_doc(
        doc,
        &name,
        Vector3::new(0.0, 0.0, 0.0),
        &marker(),
    );
    tag_note_block(doc, &name);
    name
}

/// The name a new note block takes: `REVIEWNOTE`, or the first of
/// `REVIEWNOTE2`, `REVIEWNOTE3` ... that no block uses.
pub fn free_block_name(doc: &Document) -> String {
    std::iter::once(BLOCK_NAME.to_string())
        .chain((2..).map(|n| format!("{BLOCK_NAME}{n}")))
        .find(|name| doc.block_records.get(name).is_none())
        .expect("a free block name")
}

/// Marks the block definition `name` as the note block.
pub fn tag_note_block(doc: &mut Document, name: &str) {
    crate::block_metadata::ensure_application(doc, APP_NAME);
    let Some(record) = doc.block_records.get(name).map(|record| record.handle) else {
        return;
    };
    let mut tag = ExtendedDataRecord::new(APP_NAME);
    tag.add_value(XDataValue::Integer16(FORM_VERSION));
    doc.set_object_xdata_record(record, tag);
}

/// The note block's contents, in block units with the base point at the
/// marker's lower left corner: the marker (a sheet with a folded corner) and
/// the two attribute definitions.
pub fn marker() -> Vec<EntityType> {
    let sheet = |points: &[(f64, f64)], closed: bool| {
        let mut line =
            LwPolyline::from_points(points.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
        line.is_closed = closed;
        EntityType::LwPolyline(line)
    };
    let mut comment = definition(TAG_COMMENT, "", Vector3::new(1.2, 1.0, 0.0));
    // Flag 4 is what the reference writes for a multi-line definition.
    comment.mtext_flag = MTextFlag::ConstantMultiLine;
    comment.is_multiline = true;
    comment.line_count = 1;
    comment.horizontal_alignment = HorizontalAlignment::Left;
    comment.vertical_alignment = VerticalAlignment::Top;
    comment.alignment_point = comment.insertion_point;
    let mut text = MText::new();
    text.insertion_point = comment.insertion_point;
    text.height = TEXT_HEIGHT;
    text.rectangle_width = 4.0;
    comment.embedded_mtext = Some(Box::new(text));
    vec![
        sheet(
            &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.7), (0.7, 1.0), (0.0, 1.0)],
            true,
        ),
        sheet(&[(0.7, 1.0), (0.7, 0.7), (1.0, 0.7)], false),
        EntityType::AttributeDefinition(Box::new(comment)),
        EntityType::AttributeDefinition(Box::new(definition(
            TAG_STATUS,
            NoteStatus::Open.as_attribute(),
            Vector3::new(1.2, 1.25, 0.0),
        ))),
    ]
}

fn definition(tag: &str, default: &str, at: Vector3) -> AttributeDefinition {
    let mut definition = AttributeDefinition {
        tag: tag.into(),
        prompt: tag.into(),
        default_value: default.into(),
        insertion_point: at,
        height: TEXT_HEIGHT,
        ..Default::default()
    };
    definition.flags.invisible = true;
    definition
}

/// Adds the note layer when it is missing. A layer that exists keeps the
/// settings a user gave it.
pub fn ensure_note_layer(doc: &mut Document) {
    if doc.layers.get(LAYER_NAME).is_some() {
        return;
    }
    let mut layer = document::tables::Layer::new(LAYER_NAME);
    layer.handle = doc.allocate_handle();
    layer.color = Color::from_index(2);
    layer.is_plottable = false;
    doc.layers.add(layer).expect("new note layer");
}

/// Whether `insert` places the note block.
pub fn is_note(doc: &Document, insert: &Insert) -> bool {
    note_block(doc).is_some_and(|(_, name)| name.eq_ignore_ascii_case(&insert.block_name))
}

/// A new open note at `at`, on the note layer, with `comment` as its
/// conversation. The note block must be defined.
pub fn new_note(doc: &Document, at: Vector3, scale: f64, comment: &str) -> Insert {
    let name = note_block(doc)
        .map(|(_, name)| name)
        .unwrap_or_else(|| BLOCK_NAME.into());
    let mut note = Insert::new(name, at).with_scale(scale, scale, scale);
    note.common.layer = LAYER_NAME.into();
    note.attributes = crate::attributes::attributes_from_definitions(doc, &note, |_| None);
    // The definitions are on layer 0; a placed attribute takes the note's
    // layer, so the layer hides the text with ATTDISP on too.
    for attribute in &mut note.attributes {
        attribute.common.layer = LAYER_NAME.into();
    }
    set_note_comment(&mut note, comment);
    set_note_status(&mut note, NoteStatus::Open);
    note
}

fn attribute<'a>(insert: &'a Insert, tag: &str) -> Option<&'a AttributeEntity> {
    insert
        .attributes
        .iter()
        .find(|a| a.tag.eq_ignore_ascii_case(tag))
}

fn attribute_mut<'a>(insert: &'a mut Insert, tag: &str) -> Option<&'a mut AttributeEntity> {
    insert
        .attributes
        .iter_mut()
        .find(|a| a.tag.eq_ignore_ascii_case(tag))
}

/// The conversation as plain text.
pub fn note_comment(insert: &Insert) -> String {
    attribute(insert, TAG_COMMENT)
        .map(|a| {
            thread::plain_from_attribute(
                &a.value,
                a.embedded_mtext.as_ref().map(|m| m.value.as_str()),
            )
        })
        .unwrap_or_default()
}

/// Writes the conversation. The attribute's value and its embedded MTEXT
/// both get the text with its code characters escaped: a DWG before 2018
/// keeps only the value, which is read back as MTEXT, so a backslash or a
/// brace must stay escaped there too. (`AttributeEntity::set_value` would
/// copy them in as formatting codes.)
pub fn set_note_comment(insert: &mut Insert, plain: &str) {
    set_coded_comment(insert, &thread::mtext_from_plain(plain));
}

fn set_coded_comment(insert: &mut Insert, coded: &str) {
    if let Some(comment) = attribute_mut(insert, TAG_COMMENT) {
        comment.value = coded.to_string();
        if let Some(mtext) = comment.embedded_mtext.as_mut() {
            mtext.value = coded.to_string();
        }
    }
}

/// Adds an entry at the end of the stored text. The earlier entries stay
/// as stored, with any codes another program put in them.
pub fn append_note_entry(insert: &mut Insert, author: &str, date: &str, body: &str) {
    let Some(comment) = attribute(insert, TAG_COMMENT) else {
        return;
    };
    let stored = comment
        .embedded_mtext
        .as_ref()
        .map_or(comment.value.as_str(), |mtext| mtext.value.as_str());
    let mut earlier = stored.trim_end();
    while let Some(rest) = earlier.strip_suffix("\\P") {
        earlier = rest.trim_end();
    }
    let entry = thread::mtext_from_plain(&thread::append("", author, date, body));
    let coded = if earlier.is_empty() {
        entry
    } else {
        format!("{earlier}\\P\\P{entry}")
    };
    set_coded_comment(insert, &coded);
}

pub fn note_status(insert: &Insert) -> NoteStatus {
    attribute(insert, TAG_STATUS).map_or(NoteStatus::Open, |a| NoteStatus::from_attribute(&a.value))
}

pub fn set_note_status(insert: &mut Insert, status: NoteStatus) {
    if let Some(attribute) = attribute_mut(insert, TAG_STATUS) {
        attribute.set_value(status.as_attribute());
    }
}

/// The width of a note's marker in drawing units: the marker is 1 block unit
/// wide. A mirrored note has a negative scale and the same size.
pub fn note_size(insert: &Insert) -> f64 {
    insert.x_scale().abs()
}

/// Whether two marker sizes are the same size, to a rounding error.
pub fn same_size(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

/// The marker size the notes in the space `space` (a block record) share,
/// for the next note there: the size of the most notes, and the newest
/// note's size when two sizes have as many. `None` when the space has no
/// note. Model space and each layout have a size of their own, as a layout
/// is in paper units.
pub fn space_note_size(doc: &Document, space: Handle) -> Option<f64> {
    let mut sizes: Vec<(f64, usize, u64)> = Vec::new();
    for entity in doc.entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        if insert.common.owner_handle != space || !is_note(doc, insert) {
            continue;
        }
        let size = note_size(insert);
        if !size.is_finite() {
            continue;
        }
        let newest = insert.common.handle.value();
        match sizes.iter_mut().find(|(s, _, _)| same_size(*s, size)) {
            Some((_, count, last)) => {
                *count += 1;
                *last = (*last).max(newest);
            }
            None => sizes.push((size, 1, newest)),
        }
    }
    sizes
        .into_iter()
        .max_by_key(|&(_, count, newest)| (count, newest))
        .map(|(size, _, _)| size)
}

/// Gives the note marker size `size`: the note and its attributes scale
/// about the insertion point, so the marker stays where it was placed.
pub fn set_note_size(insert: &mut Insert, size: f64) {
    let old = note_size(insert);
    if size <= 0.0 || same_size(old, size) {
        return;
    }
    let at = document::types::Matrix3::arbitrary_axis(insert.normal) * insert.insert_point;
    ocs_model::entities::insert::apply_transform(
        insert,
        &ocs_model::entities::transform::EntityTransform::Scale {
            center: glam::DVec3::new(at.x, at.y, at.z),
            factor: size / old,
        },
    );
}

#[cfg(test)]
mod thread_tests;

#[cfg(test)]
mod note_tests;
