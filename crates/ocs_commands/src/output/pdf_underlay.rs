//! A PDF underlay's page placed in an exported PDF as it is in its file:
//! lines, text and pictures of the page, not a raster of it.
//!
//! The page becomes a form `OcsUl<n>` of the sheet's resources, with copies
//! of the objects it draws with. A page that cannot be taken over whole (an
//! encrypted file, a stream or an object that does not read) is left to the
//! raster the plot has of it.

use std::collections::{BTreeSet, HashMap};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

/// A page of an underlay's file, ready to be a form.
struct Form {
    source: String,
    page: usize,
    see_through: bool,
    /// The content and everything of the form but its copied references.
    stream: Stream,
    /// The size the page shows with, points.
    size: [f32; 2],
    /// It draws with optional-content groups (layers).
    layered: bool,
}

/// The underlay pages of the document being exported.
#[derive(Default)]
pub(super) struct UnderlayForms {
    /// The page of the export being written.
    pub(super) page: usize,
    sources: HashMap<String, Option<Document>>,
    forms: Vec<Form>,
    /// Pages that stay a raster.
    refused: Vec<(String, usize)>,
    /// The pages of the export and the forms they show.
    uses: BTreeSet<(usize, usize)>,
}

/// The resource name of a form and the size its page shows with, points.
pub(super) type PlacedForm = (String, [f32; 2]);

impl UnderlayForms {
    /// The form of a page (0-based) of the PDF `source`. `see_through` makes
    /// it a transparency group, to be blended with what lies under it as one
    /// picture. With `layers` off a page that has layers is refused.
    pub(super) fn add(
        &mut self,
        source: &str,
        page: usize,
        see_through: bool,
        layers: bool,
    ) -> Option<PlacedForm> {
        let found = self.forms.iter().position(|form| {
            form.source == source && form.page == page && form.see_through == see_through
        });
        let number = match found {
            Some(number) => number,
            None => {
                if self.refused.iter().any(|(s, p)| s == source && *p == page) {
                    return None;
                }
                let doc = self
                    .sources
                    .entry(source.to_string())
                    .or_insert_with(|| {
                        let bytes = crate::scene::model::pdf_raster::source_bytes(source)?;
                        Document::load_mem(&bytes)
                            .ok()
                            .filter(|doc| !doc.is_encrypted() && !doc.was_encrypted())
                    })
                    .as_ref();
                let Some(form) = doc.and_then(|doc| page_form(doc, source, page, see_through))
                else {
                    self.refused.push((source.to_string(), page));
                    return None;
                };
                self.forms.push(form);
                self.forms.len() - 1
            }
        };
        let form = &self.forms[number];
        if form.layered && !layers {
            return None;
        }
        self.uses.insert((self.page, number));
        Some((format!("OcsUl{number}"), form.size))
    }

    /// Put the forms and what they draw with in the document, and name each
    /// in the resources of its pages.
    pub(super) fn install(self, doc: &mut Document) {
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let mut copied: HashMap<&str, HashMap<ObjectId, ObjectId>> = HashMap::new();
        let mut placed: HashMap<usize, ObjectId> = HashMap::new();
        for &(page, number) in &self.uses {
            let Some(&page_id) = pages.get(page) else {
                continue;
            };
            let form = &self.forms[number];
            let id = *placed.entry(number).or_insert_with(|| {
                let mut stream = form.stream.clone();
                if let Some(Some(source)) = self.sources.get(&form.source) {
                    let ids = copied.entry(form.source.as_str()).or_default();
                    copy_references(source, doc, &mut stream.dict, ids);
                }
                doc.add_object(stream)
            });
            super::pdf_export::name_page_resource(
                doc,
                page_id,
                "XObject",
                format!("OcsUl{number}"),
                Object::Reference(id),
            );
        }
        for (source, ids) in &copied {
            if let Some(Some(source)) = self.sources.get(*source) {
                add_layers(source, doc, ids);
            }
        }
    }
}

/// The page as a form whose lower-left corner, as shown, is the origin.
fn page_form(doc: &Document, source: &str, page: usize, see_through: bool) -> Option<Form> {
    let page_id = *doc.get_pages().get(&u32::try_from(page + 1).ok()?)?;
    let media = rectangle(doc, inherited(doc, page_id, b"MediaBox")?)?;
    let shown = match inherited(doc, page_id, b"CropBox") {
        Some(crop) => {
            let crop = rectangle(doc, crop)?;
            [
                crop[0].max(media[0]),
                crop[1].max(media[1]),
                crop[2].min(media[2]),
                crop[3].min(media[3]),
            ]
        }
        None => media,
    };
    let [x0, y0, x1, y1] = shown;
    let (w, h) = (x1 - x0, y1 - y0);
    if !(w >= 1.0 && h >= 1.0) {
        return None;
    }
    let turned = match inherited(doc, page_id, b"Rotate") {
        Some(angle) => resolved(doc, angle)?.as_i64().ok()?.rem_euclid(360),
        None => 0,
    };
    // The page is turned clockwise when shown.
    let (matrix, size) = match turned {
        0 => ([1.0, 0.0, 0.0, 1.0, -x0, -y0], [w, h]),
        90 => ([0.0, -1.0, 1.0, 0.0, -y0, x1], [h, w]),
        180 => ([-1.0, 0.0, 0.0, -1.0, x1, y1], [w, h]),
        270 => ([0.0, 1.0, -1.0, 0.0, y1, -x0], [h, w]),
        _ => return None,
    };

    let dict = doc.get_dictionary(page_id).ok()?;
    let mut content = Vec::new();
    let mut add = |object: &Object| -> Option<()> {
        let stream = resolved(doc, object)?.as_stream().ok()?;
        content.extend(stream.decompressed_content().ok()?);
        // Streams of one page break between two tokens.
        content.push(b'\n');
        Some(())
    };
    match resolved(doc, dict.get(b"Contents").ok()?)? {
        Object::Array(parts) => parts.iter().try_for_each(&mut add)?,
        one => add(one)?,
    }

    let mut form = Dictionary::new();
    form.set("Type", "XObject");
    form.set("Subtype", "Form");
    form.set("BBox", shown.map(Object::from).to_vec());
    form.set("Matrix", matrix.map(Object::from).to_vec());
    form.set(
        "Resources",
        match inherited(doc, page_id, b"Resources") {
            Some(resources) => resolved(doc, resources)?.clone(),
            None => Object::Dictionary(Dictionary::new()),
        },
    );
    let group = match dict.get(b"Group") {
        Ok(group) => Some(resolved(doc, group)?.as_dict().ok()?.clone()),
        Err(_) => see_through.then(|| {
            Dictionary::from_iter([
                ("S", Object::from("Transparency")),
                ("CS", Object::from("DeviceRGB")),
            ])
        }),
    };
    if let Some(mut group) = group {
        // A page is blended by itself, then laid on what is under it.
        group.set("I", true);
        form.set("Group", group);
    }
    let layered = reaches_layers(doc, &form)?;
    let mut stream = Stream::new(form, content);
    let _ = stream.compress();
    Some(Form {
        source: source.to_string(),
        page,
        see_through,
        stream,
        size: size.map(|side| side as f32),
        layered,
    })
}

/// A page's entry, or the one it inherits.
fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut dict = doc.get_dictionary(page).ok()?;
    // A page tree is a few levels deep; a loop in a broken one ends here.
    for _ in 0..64 {
        if let Ok(value) = dict.get(key) {
            return Some(value);
        }
        dict = resolved(doc, dict.get(b"Parent").ok()?)?.as_dict().ok()?;
    }
    None
}

fn resolved<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    doc.dereference(object).ok().map(|(_, object)| object)
}

/// A rectangle's lower-left and upper-right corners.
fn rectangle(doc: &Document, object: &Object) -> Option<[f64; 4]> {
    let sides = resolved(doc, object)?.as_array().ok()?;
    let mut values = [0.0; 4];
    if sides.len() != 4 {
        return None;
    }
    for (value, side) in values.iter_mut().zip(sides) {
        *value = match resolved(doc, side)? {
            Object::Integer(number) => *number as f64,
            Object::Real(number) => f64::from(*number),
            _ => return None,
        };
    }
    let [a, b, c, d] = values;
    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

/// Notes about a picture or form that say nothing of how it is drawn, and
/// can lead to large parts of the file.
const NOTES: [&[u8]; 4] = [b"Metadata", b"PieceInfo", b"StructParent", b"StructParents"];

/// The dictionary of `object`, without its notes when it is a stream's.
fn drop_notes(object: &mut Object) {
    if let Object::Stream(stream) = object {
        for key in NOTES {
            stream.dict.remove(key);
        }
    }
}

/// A part of the file's own structure (its pages, their annotations, the
/// structure tree), which drawing never needs.
fn is_structure(object: &Object) -> bool {
    object
        .as_dict()
        .ok()
        .and_then(|dict| dict.get(b"Type").ok()?.as_name().ok())
        .is_some_and(|kind| {
            matches!(
                kind,
                b"Page" | b"Pages" | b"Catalog" | b"Annot" | b"StructTreeRoot" | b"StructElem"
            )
        })
}

fn is_layer(object: &Object) -> bool {
    object.as_dict().is_ok_and(|dict| dict.has_type(b"OCG"))
}

/// Call `each` on every reference in `object`.
fn each_reference(object: &mut Object, each: &mut impl FnMut(&mut Object)) {
    match object {
        Object::Reference(_) => each(object),
        Object::Array(items) => items.iter_mut().for_each(|item| each_reference(item, each)),
        Object::Dictionary(dict) => dict
            .iter_mut()
            .for_each(|(_, value)| each_reference(value, each)),
        Object::Stream(stream) => stream
            .dict
            .iter_mut()
            .for_each(|(_, value)| each_reference(value, each)),
        _ => {}
    }
}

/// Whether the form draws with layers; `None` when an object it leads to is
/// not in the file, or did not read.
fn reaches_layers(doc: &Document, form: &Dictionary) -> Option<bool> {
    let mut seen: BTreeSet<ObjectId> = BTreeSet::new();
    let mut open = vec![Object::Dictionary(form.clone())];
    let (mut layers, mut whole) = (false, true);
    while let Some(mut object) = open.pop() {
        each_reference(&mut object, &mut |reference| {
            let Ok(id) = reference.as_reference() else {
                return;
            };
            if !seen.insert(id) {
                return;
            }
            let Some(target) = doc.objects.get(&id) else {
                whole = false;
                return;
            };
            if is_structure(target) {
                return;
            }
            layers |= is_layer(target);
            // Only the dictionary of a stream leads on.
            let mut target = match target {
                Object::Stream(stream) => Object::Stream(Stream::new(stream.dict.clone(), vec![])),
                other => other.clone(),
            };
            drop_notes(&mut target);
            open.push(target);
        });
    }
    whole.then_some(layers)
}

/// Copy what `dict` refers to in `source` into `doc`, and let it refer to
/// the copies. `ids` has the copies made before.
fn copy_references(
    source: &Document,
    doc: &mut Document,
    dict: &mut Dictionary,
    ids: &mut HashMap<ObjectId, ObjectId>,
) {
    let mut open = Vec::new();
    let mut moved = |reference: &mut Object, doc: &mut Document, open: &mut Vec<ObjectId>| {
        let Ok(id) = reference.as_reference() else {
            return;
        };
        if source.objects.get(&id).is_none_or(is_structure) {
            *reference = Object::Null;
            return;
        }
        let copy = *ids.entry(id).or_insert_with(|| {
            open.push(id);
            doc.new_object_id()
        });
        *reference = Object::Reference(copy);
    };
    for (_, value) in dict.iter_mut() {
        each_reference(value, &mut |reference| moved(reference, doc, &mut open));
    }
    let mut copies = Vec::new();
    while let Some(id) = open.pop() {
        let Some(mut object) = source.objects.get(&id).cloned() else {
            continue;
        };
        drop_notes(&mut object);
        if let Object::Stream(stream) = &mut object {
            // Its own length, which the file may keep as another object.
            stream.dict.set("Length", stream.content.len() as i64);
        }
        each_reference(&mut object, &mut |reference| {
            moved(reference, doc, &mut open)
        });
        copies.push((id, object));
    }
    for (id, object) in copies {
        doc.objects.insert(ids[&id], object);
    }
}

/// List the copied layers in the document, hidden where the underlay hides
/// them. They stay out of the viewer's list of layers, which has the
/// drawing's.
fn add_layers(source: &Document, doc: &mut Document, ids: &HashMap<ObjectId, ObjectId>) {
    let layers: Vec<(ObjectId, ObjectId)> = {
        let mut layers: Vec<_> = ids
            .iter()
            .filter(|(id, _)| source.objects.get(id).is_some_and(is_layer))
            .map(|(id, copy)| (*id, *copy))
            .collect();
        layers.sort_unstable();
        layers
    };
    if layers.is_empty() {
        return;
    }
    let config = source
        .catalog()
        .ok()
        .and_then(|catalog| resolved(source, catalog.get(b"OCProperties").ok()?)?.as_dict().ok())
        .and_then(|properties| resolved(source, properties.get(b"D").ok()?)?.as_dict().ok());
    let listed = |key: &[u8], id: ObjectId| {
        config
            .and_then(|config| resolved(source, config.get(key).ok()?)?.as_array().ok())
            .is_some_and(|list| list.iter().any(|item| item.as_reference().is_ok_and(|item| item == id)))
    };
    let off_by_default = config
        .and_then(|config| config.get(b"BaseState").ok()?.as_name().ok())
        .is_some_and(|state| state == b"OFF");
    let shown = |id| {
        if off_by_default {
            listed(b"ON", id)
        } else {
            !listed(b"OFF", id)
        }
    };

    let Ok(catalog) = doc.catalog_mut() else {
        return;
    };
    if !catalog.has(b"OCProperties") {
        catalog.set("OCProperties", Dictionary::new());
    }
    let Some(properties) = catalog
        .get_mut(b"OCProperties")
        .ok()
        .and_then(|properties| properties.as_dict_mut().ok())
    else {
        return;
    };
    append(properties, "OCGs", layers.iter().map(|(_, copy)| *copy));
    if !properties.has(b"D") {
        properties.set("D", Dictionary::new());
    }
    if let Ok(config) = properties.get_mut(b"D").and_then(Object::as_dict_mut) {
        let state = |on: bool| {
            layers
                .iter()
                .filter(move |(id, _)| shown(*id) == on)
                .map(|(_, copy)| *copy)
        };
        append(config, "ON", state(true));
        append(config, "OFF", state(false));
    }
}

/// Add references to a dictionary's list, making it when there is none.
fn append(dict: &mut Dictionary, key: &str, ids: impl Iterator<Item = ObjectId>) {
    let ids: Vec<Object> = ids.map(Object::Reference).collect();
    match dict.get_mut(key.as_bytes()) {
        Ok(Object::Array(list)) => list.extend(ids),
        _ => dict.set(key, ids),
    }
}

#[cfg(test)]
#[path = "pdf_underlay_tests.rs"]
mod tests;
