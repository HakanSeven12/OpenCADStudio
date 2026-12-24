//! Keynotes: a numbered list of notes kept in the drawing, tags that show a
//! note's key, and legends that list the notes of a sheet.
//!
//! The list is one XRECORD in the named-object dictionary. A tag is an
//! ordinary MULTILEADER whose text is written from the list, with the key in
//! its XDATA; a legend is an ordinary table marked the same way. Another
//! program shows, edits and keeps all three as they are.

use document::entities::EntityCommon;
use document::objects::{ObjectType, XRecord, XRecordEntry, XRecordValue};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use std::cmp::Ordering;

/// The entry of the list in the named-object dictionary.
const LIST: &str = "OCS_KEYNOTES";
/// The registered applications of the marks on tags and legends.
pub const TAG_APP: &str = "OCS_KEYNOTE";
pub const LEGEND_APP: &str = "OCS_KEYNOTE_LEGEND";

/// One note of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keynote {
    pub key: String,
    pub text: String,
    /// The note is withdrawn; its key stays taken, so the keys after it keep
    /// their numbers. Legends say so.
    pub not_used: bool,
}

/// What a tag shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tag {
    pub key: String,
    /// Words of this tag only, shown in brackets.
    pub qualifier: String,
    /// The note's text after its key.
    pub with_text: bool,
}

/// Keys in reading order: digits by their number (`2` before `10`), the rest
/// by letter without regard to case.
pub fn compare_keys(a: &str, b: &str) -> Ordering {
    fn parts(key: &str) -> Vec<(bool, String)> {
        let mut parts: Vec<(bool, String)> = Vec::new();
        for c in key.chars() {
            let digit = c.is_ascii_digit();
            match parts.last_mut() {
                Some((was_digit, part)) if *was_digit == digit => part.push(c),
                _ => parts.push((digit, c.to_string())),
            }
        }
        parts
    }
    let (left, right) = (parts(a), parts(b));
    for ((a_digit, a), (b_digit, b)) in left.iter().zip(&right) {
        let order = if *a_digit && *b_digit {
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            a.len().cmp(&b.len()).then_with(|| a.cmp(b))
        } else {
            a.to_lowercase().cmp(&b.to_lowercase())
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

fn list_record(doc: &Document) -> Option<Handle> {
    let root = doc.header.named_objects_dict_handle;
    let Some(ObjectType::Dictionary(root)) = doc.objects.get(&root) else {
        return None;
    };
    root.get(LIST)
}

/// The drawing's keynotes, in key order.
pub fn list(doc: &Document) -> Vec<Keynote> {
    let Some(ObjectType::XRecord(record)) = list_record(doc).and_then(|h| doc.objects.get(&h)) else {
        return Vec::new();
    };
    let mut notes: Vec<Keynote> = Vec::new();
    for entry in &record.entries {
        match (entry.code, &entry.value) {
            (300, XRecordValue::String(key)) => {
                notes.push(Keynote { key: key.clone(), text: String::new(), not_used: false })
            }
            (301, XRecordValue::String(text)) => {
                if let Some(note) = notes.last_mut() {
                    note.text = text.clone();
                }
            }
            (290, value) => {
                if let (Some(note), Some(value)) = (notes.last_mut(), value.as_bool()) {
                    note.not_used = value;
                }
            }
            _ => {}
        }
    }
    notes.retain(|note| !note.key.is_empty());
    notes.sort_by(|a, b| compare_keys(&a.key, &b.key));
    notes
}

/// Writes the list back, or removes it when it is empty.
pub fn store(doc: &mut Document, notes: &[Keynote]) {
    let root = doc.header.named_objects_dict_handle;
    let existing = list_record(doc);
    if notes.is_empty() {
        if let Some(handle) = existing {
            doc.objects.remove(&handle);
            if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
                root.entries.retain(|(_, entry)| *entry != handle);
            }
        }
        return;
    }
    let mut entries = Vec::with_capacity(notes.len() * 3);
    for note in notes {
        entries.push(XRecordEntry::string(300, &note.key));
        entries.push(XRecordEntry::string(301, &note.text));
        entries.push(XRecordEntry::new(290, XRecordValue::Bool(note.not_used)));
    }
    let handle = existing.unwrap_or_else(|| doc.allocate_handle());
    let mut record = XRecord::new();
    record.handle = handle;
    record.owner = root;
    record.reactors = vec![root];
    record.entries = entries;
    doc.objects.insert(handle, ObjectType::XRecord(record));
    if existing.is_none() {
        if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
            root.entries.push((LIST.to_string(), handle));
        }
    }
}

/// The note `key` names, without regard to case.
pub fn find<'a>(notes: &'a [Keynote], key: &str) -> Option<&'a Keynote> {
    notes.iter().find(|note| note.key.eq_ignore_ascii_case(key))
}

/// The first whole number above every key that is one.
pub fn next_number(notes: &[Keynote]) -> String {
    let last = notes.iter().filter_map(|note| note.key.parse::<u32>().ok()).max();
    last.map_or(1, |last| last.saturating_add(1)).to_string()
}

pub fn tag(common: &EntityCommon) -> Option<Tag> {
    let record = common.extended_data.get_record(TAG_APP)?;
    let mut texts = record.values.iter().filter_map(|value| match value {
        XDataValue::String(text) => Some(text.clone()),
        _ => None,
    });
    let key = texts.next().filter(|key| !key.is_empty())?;
    let with_text = record.values.iter().any(|value| matches!(value, XDataValue::Integer16(1)));
    Some(Tag { key, qualifier: texts.next().unwrap_or_default(), with_text })
}

pub fn tag_values(tag: &Tag) -> Vec<XDataValue> {
    vec![
        XDataValue::String(tag.key.clone()),
        XDataValue::String(tag.qualifier.clone()),
        XDataValue::Integer16(i16::from(tag.with_text)),
    ]
}

pub fn is_legend(common: &EntityCommon) -> bool {
    common.extended_data.get_record(LEGEND_APP).is_some()
}

/// `text` as MTEXT contents that show it unchanged.
fn mtext(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => out.extend(['\\', c]),
            '\n' => out.push_str("\\P"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// The MTEXT contents of `tag`; `None` when the list has no such key, and the
/// tag keeps the text it has.
pub fn tag_text(notes: &[Keynote], tag: &Tag) -> Option<String> {
    let note = find(notes, &tag.key)?;
    let mut text = note.key.clone();
    if tag.with_text && !note.text.is_empty() {
        text = format!("{text} - {}", note.text);
    }
    if !tag.qualifier.is_empty() {
        text = format!("{text} ({})", tag.qualifier);
    }
    Some(mtext(&text))
}

/// Every tag of the drawing whose text is not what the list says, with the
/// text it should have.
pub fn stale_tags(doc: &Document, notes: &[Keynote]) -> Vec<(Handle, String)> {
    doc.entities()
        .filter_map(|entity| {
            let EntityType::MultiLeader(leader) = entity else { return None };
            let text = tag_text(notes, &tag(&leader.common)?)?;
            (leader.text() != Some(text.as_str())).then_some((leader.common.handle, text))
        })
        .collect()
}

/// The list as tab-separated text, a note per line: key, text and, for a
/// withdrawn one, `-`.
pub fn to_text(notes: &[Keynote]) -> String {
    let field = |text: &str| text.replace(['\t', '\n', '\r'], " ");
    notes
        .iter()
        .map(|note| {
            let mark = if note.not_used { "\t-" } else { "" };
            format!("{}\t{}{mark}\r\n", field(&note.key), field(&note.text))
        })
        .collect()
}

/// The notes of a tab-separated list. A third column other than `-` (some
/// lists name the parent key there) does not matter; a line without a key is
/// left out.
pub fn from_text(text: &str) -> Vec<Keynote> {
    text.trim_start_matches('\u{FEFF}')
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::trim);
            let key = fields.next().filter(|key| !key.is_empty())?;
            let text = fields.next().unwrap_or_default();
            Some(Keynote { key: key.into(), text: text.into(), not_used: fields.next() == Some("-") })
        })
        .collect()
}

/// `notes` with `new` added; a key both have takes the new text.
pub fn merge(notes: &mut Vec<Keynote>, new: Vec<Keynote>) {
    for note in new {
        match notes.iter_mut().find(|old| old.key.eq_ignore_ascii_case(&note.key)) {
            Some(old) => *old = note,
            None => notes.push(note),
        }
    }
    notes.sort_by(|a, b| compare_keys(&a.key, &b.key));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: &str, text: &str) -> Keynote {
        Keynote { key: key.into(), text: text.into(), not_used: false }
    }

    #[test]
    fn keys_sort_as_they_are_read() {
        let mut keys = ["10", "2", "09 29 00.B", "09 29 00.A", "a3", "A1", "9 5"];
        keys.sort_by(|a, b| compare_keys(a, b));
        assert_eq!(keys, ["2", "9 5", "09 29 00.A", "09 29 00.B", "10", "A1", "a3"]);
    }

    #[test]
    fn the_list_is_kept_in_the_drawing() {
        let mut doc = Document::new();
        let withdrawn = Keynote { not_used: true, ..note("2", "") };
        store(&mut doc, &[note("10", "Gypsum\tboard {5/8}"), withdrawn.clone()]);
        let bytes = document::DwgWriter::write_to_vec(&doc).unwrap();
        let mut doc = document::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap();
        assert_eq!(list(&doc), [withdrawn, note("10", "Gypsum\tboard {5/8}")]);
        store(&mut doc, &[]);
        assert!(list(&doc).is_empty() && list_record(&doc).is_none());
    }

    #[test]
    fn a_tag_reads_its_note_and_its_own_words() {
        let notes = [note("09 29 00.A", "5/8\" {TYPE X}")];
        let mut tag = Tag { key: "09 29 00.a".into(), qualifier: "2 LAYERS".into(), with_text: false };
        assert_eq!(tag_text(&notes, &tag).unwrap(), "09 29 00.A (2 LAYERS)");
        tag.with_text = true;
        assert_eq!(tag_text(&notes, &tag).unwrap(), "09 29 00.A - 5/8\" \\{TYPE X\\} (2 LAYERS)");
        tag.key = "1".into();
        assert_eq!(tag_text(&notes, &tag), None);
    }

    #[test]
    fn a_text_list_comes_back_as_it_went() {
        let notes = vec![note("1", "Stud wall"), Keynote { not_used: true, ..note("2", "Gone") }];
        assert_eq!(from_text(&to_text(&notes)), notes);
        // A parent key in the third column, and lines without a key.
        assert_eq!(from_text("\u{FEFF}03 30\tConcrete\t03\n\n\tno key"), [note("03 30", "Concrete")]);
        let mut merged = notes.clone();
        merge(&mut merged, vec![note("2", "Back"), note("0", "First")]);
        assert_eq!(merged, [note("0", "First"), note("1", "Stud wall"), note("2", "Back")]);
        assert_eq!(next_number(&merged), "3");
    }
}
