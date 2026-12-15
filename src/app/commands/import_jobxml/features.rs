//! The importer-owned JobXML feature snapshot on a COGO point (#4968).
//! The versioned text record is independent of native point properties.
//! 1 kind, 90 version, 90 feature count; each feature: its code,
//! 90 attribute count, then the ordered name/value pairs. Each string is
//! a 90 chunk count followed by that many 3 strings (zero for empty).
//! Counts preserve boundaries even for repeated and empty features.

use document::objects::{ObjectType, XRecord, XRecordEntry, XRecordValue};
use document::{Document, Handle};
use ocs_survey::{Attribute, Feature};

const KEY: &str = "OCS_JOBXML_FEATURES";
const KIND: &str = "OcsJobXmlFeatures";
const VERSION: i32 = 1;
// Same conservative encoded-width chunk size as saved_filters.rs.
const CHUNK: usize = 240;
// Importer safety limits, not DWG format limits. Refuse rather than truncate.
const MAX_ENTRIES: usize = 65_536;
const MAX_TEXT: usize = 1024 * 1024;
type Error = &'static str;

fn width(c: char) -> usize {
    match c as u32 {
        0..=0x7f => 1,
        0x80..=0xffff => 7,
        _ => 14,
    }
}

fn count(value: usize) -> Result<XRecordEntry, Error> {
    if value > MAX_ENTRIES {
        return Err("JobXML feature snapshot is too large");
    }
    Ok(XRecordEntry::int32(90, value as i32))
}

fn push(entries: &mut Vec<XRecordEntry>, entry: XRecordEntry) -> Result<(), Error> {
    if entries.len() == MAX_ENTRIES {
        return Err("JobXML feature snapshot is too large");
    }
    entries.push(entry);
    Ok(())
}

fn text(
    entries: &mut Vec<XRecordEntry>,
    budget: &mut usize,
    value: &str,
) -> Result<(), Error> {
    let index = entries.len();
    push(entries, count(0)?)?;
    let mut part = String::new();
    let mut length = 0;
    for c in value.chars() {
        let w = width(c);
        if c == '\0' || w > *budget {
            return Err("JobXML feature text cannot be stored without loss");
        }
        *budget -= w;
        if length + w > CHUNK {
            push(entries, XRecordEntry::string(3, std::mem::take(&mut part)))?;
            length = 0;
        }
        part.push(c);
        length += w;
    }
    if !part.is_empty() {
        push(entries, XRecordEntry::string(3, part))?;
    }
    entries[index] = count(entries.len() - index - 1)?;
    Ok(())
}

fn encode(features: &[Feature]) -> Result<Vec<XRecordEntry>, Error> {
    let mut entries = vec![
        XRecordEntry::string(1, KIND),
        XRecordEntry::int32(90, VERSION),
        count(features.len())?,
    ];
    let mut budget = MAX_TEXT;
    for feature in features {
        text(&mut entries, &mut budget, &feature.code)?;
        push(&mut entries, count(feature.attributes.len())?)?;
        for attribute in &feature.attributes {
            text(&mut entries, &mut budget, &attribute.name)?;
            text(&mut entries, &mut budget, &attribute.value)?;
        }
    }
    Ok(entries)
}

struct Reader<'a> {
    entries: std::slice::Iter<'a, XRecordEntry>,
    budget: usize,
}

impl<'a> Reader<'a> {
    fn next(&mut self, code: i32) -> Result<&'a XRecordValue, Error> {
        let entry = self.entries.next().ok_or("truncated JobXML feature record")?;
        if entry.code != code {
            return Err("invalid JobXML feature record group code");
        }
        Ok(&entry.value)
    }

    fn count(&mut self) -> Result<usize, Error> {
        match self.next(90)? {
            XRecordValue::Int32(n) if *n >= 0 && (*n as usize) <= self.entries.len() => {
                Ok(*n as usize)
            }
            _ => Err("invalid JobXML feature record count"),
        }
    }

    fn text(&mut self) -> Result<String, Error> {
        let mut value = String::new();
        for _ in 0..self.count()? {
            let Some(part) = self.next(3)?.as_string() else {
                return Err("invalid JobXML feature record text");
            };
            // The writer never produces an empty or oversized chunk.
            if part.is_empty() || part.len() > CHUNK || part.contains('\0') {
                return Err("invalid JobXML feature record chunk");
            }
            let length = part.chars().map(width).sum::<usize>();
            if length > CHUNK || length > self.budget {
                return Err("JobXML feature snapshot is too large");
            }
            self.budget -= length;
            value.push_str(part);
        }
        Ok(value)
    }
}

fn decode(record: &XRecord) -> Result<Vec<Feature>, Error> {
    if !record.entries_complete || !record.object_references.is_empty()
        || record.entries.len() > MAX_ENTRIES
    {
        return Err("incomplete or unsupported JobXML feature record");
    }
    let mut reader = Reader {
        entries: record.entries.iter(),
        budget: MAX_TEXT,
    };
    if reader.next(1)?.as_string() != Some(KIND)
        || reader.next(90)? != &XRecordValue::Int32(VERSION)
    {
        return Err("unknown JobXML feature record kind or version");
    }
    let mut features = Vec::new();
    for _ in 0..reader.count()? {
        let code = reader.text()?;
        let mut attributes = Vec::new();
        for _ in 0..reader.count()? {
            attributes.push(Attribute {
                name: reader.text()?,
                value: reader.text()?,
            });
        }
        features.push(Feature { code, attributes });
    }
    if reader.entries.next().is_some() {
        return Err("unexpected trailing data in JobXML feature record");
    }
    Ok(features)
}

// Do not use Document::xrecord alone: it cannot distinguish a missing
// importer record from a dangling link or a same-key non-XRecord object.
fn record(doc: &Document, owner: Handle) -> Result<Option<&XRecord>, Error> {
    if doc.get_entity(owner).is_none() {
        return Err("JobXML feature owner is missing");
    }
    let Some(handle) = doc.extension_dictionary_handle(owner) else {
        return Ok(None);
    };
    let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get(&handle) else {
        return Err("invalid JobXML feature extension dictionary");
    };
    if dictionary.owner != owner || dictionary.handle != handle {
        return Err("invalid JobXML feature dictionary owner");
    }
    let mut matches = dictionary.entries.iter().filter(|(key, _)| key.eq_ignore_ascii_case(KEY));
    let Some((_, record_handle)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err("duplicate JobXML feature dictionary key");
    }
    let Some(ObjectType::XRecord(record)) = doc.objects.get(record_handle) else {
        return Err("JobXML feature dictionary key is not an XRecord");
    };
    if record.owner != handle || record.handle != *record_handle {
        return Err("invalid JobXML feature record owner");
    }
    Ok(Some(record))
}

pub(super) fn read(doc: &Document, owner: Handle) -> Result<Option<Vec<Feature>>, Error> {
    record(doc, owner)?.map(decode).transpose()
}

/// Prepare before the point or its coordinates are modified. A missing
/// incoming snapshot means leave existing storage alone, even on reimport.
pub(super) fn prepare(
    doc: &Document,
    owner: Option<Handle>,
    incoming: Option<&[Feature]>,
) -> Result<Option<Vec<XRecordEntry>>, Error> {
    let Some(incoming) = incoming else {
        return Ok(None);
    };
    if let Some(owner) = owner {
        if read(doc, owner)?.as_deref() == Some(incoming) {
            return Ok(None);
        }
    }
    encode(incoming).map(Some)
}

/// Use only with a prepared payload. The caller retains the import's
/// existing undo scope; both the owner attachment and objects are recorded.
pub(super) fn write(doc: &mut Document, owner: Handle, entries: Vec<XRecordEntry>) -> Result<(), Error> {
    // Recheck the ownership path. A collision must never be replaced by
    // ensure_xrecord, which otherwise treats a non-XRecord as absent.
    let handle = match record(doc, owner)? {
        Some(existing) => {
            decode(existing)?;
            existing.handle
        }
        None => doc.ensure_xrecord(owner, KEY),
    };
    let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&handle) else {
        return Err("unable to create JobXML feature record");
    };
    record.clear();
    record.entries = entries;
    record.raw_data.clear();
    record.raw_dwg_data = None;
    record.raw_dwg_handle_bits = 0;
    record.raw_dwg_version = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::classes::civil;
    use document::types::Vector3;

    fn point(doc: &mut Document) -> Handle {
        civil::add_cogo_point(doc, Some(1), Vector3::new(1.0, 2.0, 3.0), None, None, None)
            .unwrap()
    }

    fn sample() -> Vec<Feature> {
        vec![
            Feature {
                code: "TREE".into(),
                attributes: vec![
                    Attribute { name: " Label ".into(), value: " 00123 ".into() },
                    Attribute { name: " Label ".into(), value: "Ä😀\n\t& ".repeat(120) },
                    Attribute { name: "".into(), value: "".into() },
                    Attribute { name: "Blank".into(), value: "  ".into() },
                ],
            },
            Feature { code: "TREE".into(), attributes: Vec::new() },
        ]
    }

    #[test]
    fn jobxml_snapshot_dwg_roundtrip_and_coordinate_edit() {
        let mut doc = Document::new();
        let owner = point(&mut doc);
        let foreign = doc.ensure_xrecord(owner, "FOREIGN");
        if let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&foreign) {
            record.add_string(1, "keep");
        }
        let features = sample();
        assert_eq!(read(&doc, owner).unwrap(), None);
        let entries = prepare(&doc, Some(owner), Some(&features)).unwrap().unwrap();
        write(&mut doc, owner, entries).unwrap();
        assert_eq!(read(&doc, owner).unwrap().as_ref(), Some(&features));
        assert!(prepare(&doc, Some(owner), Some(&features)).unwrap().is_none());
        assert!(prepare(&doc, Some(owner), None).unwrap().is_none());
        let original_handle = record(&doc, owner).unwrap().unwrap().handle;

        civil::set_cogo_point(&mut doc, owner, 1, Vector3::new(4.0, 5.0, 6.0), None).unwrap();
        let dwg = document::DwgWriter::write_to_vec(&doc).unwrap();
        let mut reopened = document::DwgReader::from_stream(std::io::Cursor::new(dwg))
            .read().unwrap();
        assert_eq!(read(&reopened, owner).unwrap().as_ref(), Some(&features));
        assert_eq!(record(&reopened, owner).unwrap().unwrap().handle, original_handle);
        assert_eq!(reopened.xrecord(owner, "FOREIGN").unwrap().entries,
            vec![XRecordEntry::string(1, "keep")]);

        let empty = prepare(&reopened, Some(owner), Some(&[])).unwrap().unwrap();
        write(&mut reopened, owner, empty).unwrap();
        assert_eq!(read(&reopened, owner).unwrap(), Some(Vec::new()));
        assert!(prepare(&reopened, Some(owner), Some(&[])).unwrap().is_none());
        let dwg = document::DwgWriter::write_to_vec(&reopened).unwrap();
        let reopened = document::DwgReader::from_stream(std::io::Cursor::new(dwg))
            .read().unwrap();
        assert_eq!(read(&reopened, owner).unwrap(), Some(Vec::new()));
    }

    #[test]
    fn jobxml_snapshot_refuses_bad_versions_and_malformed_data() {
        let mut doc = Document::new();
        let owner = point(&mut doc);
        let features = sample();
        let entries = encode(&features).unwrap();
        let mut bad = XRecord::new();
        bad.entries = entries.clone();
        bad.entries[1] = XRecordEntry::int32(90, 2);
        assert!(decode(&bad).is_err());
        bad.entries = entries.clone();
        bad.entries.pop();
        assert!(decode(&bad).is_err());
        bad.entries = entries.clone();
        bad.entries.push(XRecordEntry::string(3, "unexpected"));
        assert!(decode(&bad).is_err());
        bad.entries = entries.clone();
        bad.entries_complete = false;
        assert!(decode(&bad).is_err());

        let mut oversized = sample();
        oversized[0].attributes[0].value = "x".repeat(MAX_TEXT + 1);
        assert!(prepare(&doc, Some(owner), Some(&oversized)).is_err());
        assert!(doc.extension_dictionary_handle(owner).is_none());
        write(&mut doc, owner, entries).unwrap();
        let record = doc.xrecord_mut(owner, KEY).unwrap();
        record.entries[1] = XRecordEntry::int32(90, 123);
        let original = record.entries.clone();
        assert!(prepare(&doc, Some(owner), Some(&[])).is_err());
        assert_eq!(doc.xrecord(owner, KEY).unwrap().entries, original);
    }

    #[test]
    fn jobxml_snapshot_refuses_dictionary_key_collision() {
        let mut doc = Document::new();
        let owner = point(&mut doc);
        let dictionary = doc.ensure_extension_dictionary(owner);
        if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&dictionary) {
            // A malformed same-key non-XRecord entry must not be overwritten.
            d.add_entry(KEY, dictionary);
        }
        let before = doc.objects.len();
        assert!(prepare(&doc, Some(owner), Some(&[])).is_err());
        assert_eq!(doc.objects.len(), before);
        let Some(ObjectType::Dictionary(d)) = doc.objects.get(&dictionary) else {
            panic!("dictionary missing");
        };
        assert_eq!(d.get(KEY), Some(dictionary));
    }
}
