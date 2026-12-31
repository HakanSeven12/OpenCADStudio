// What a PDF holds besides its pages: the document information, object data,
// links, bookmarks, page labels and scales.

use super::*;

/// Say what the file is. printpdf heads it PDF 1.3, under which transparency
/// (1.4), layers (1.5) and an OpenType font program (1.6) do not exist, claims
/// the PDF/X print standard the plot does not follow, and leaves the program
/// that wrote it empty.
pub(super) fn describe_document(doc: &mut lopdf::Document) {
    doc.version = "1.7".to_string();
    let Ok(id) = doc.trailer.get(b"Info").and_then(lopdf::Object::as_reference) else {
        return;
    };
    let Ok(info) = doc.get_dictionary_mut(id) else {
        return;
    };
    info.remove(b"GTS_PDFXVersion");
    // Of the PDF/X claim too: a random word no reader knows.
    info.remove(b"Identifier");
    for key in ["Author", "Subject", "Keywords"] {
        info.remove(key.as_bytes());
    }
    info.set("Creator", pdf_text_string("Open CAD Studio"));
    info.set("Producer", pdf_text_string("Open CAD Studio"));
}

/// Write the document information dictionary: `/Title` (when given) and
/// the creation and modification dates, which printpdf otherwise leaves at
/// 1970-01-01 under the fixed title "Open CAD Studio Export".
pub(crate) fn set_document_info(
    doc: &mut lopdf::Document,
    title: Option<&str>,
    now: std::time::SystemTime,
) {
    use lopdf::{Dictionary, Object, StringFormat};
    let date = crate::io::pdf_compact::pdf_date(now);
    let date = Object::String(date.into_bytes(), StringFormat::Literal);
    let info_id = match doc.trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(id) if doc.get_dictionary(id).is_ok() => id,
        _ => {
            let id = doc.add_object(Dictionary::new());
            doc.trailer.set("Info", Object::Reference(id));
            id
        }
    };
    let Ok(info) = doc.get_dictionary_mut(info_id) else {
        return;
    };
    if let Some(title) = title.map(str::trim).filter(|title| !title.is_empty()) {
        info.set("Title", pdf_text_string(title));
    }
    info.set("CreationDate", date.clone());
    info.set("ModDate", date);
}

/// A PDF text string: PDFDocEncoding for ASCII, otherwise UTF-16BE with the
/// byte-order mark, so a title such as "Drzwi wejściowe" keeps its letters.
fn pdf_text_string(text: &str) -> lopdf::Object {
    use lopdf::{Object, StringFormat};
    if text.is_ascii() {
        return Object::String(text.as_bytes().to_vec(), StringFormat::Literal);
    }
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

/// List the data of the tagged block references in the structure tree, as
/// ISO 32000-1 user properties (14.7.5.4): one `/Figure` element per object
/// and page, its marked-content ids as kids and its properties as a
/// `/UserProperties` attribute object. `tagged[page][mcid]` is the index of
/// the object in that page's `object_data`.
pub(super) fn install_object_data(doc: &mut lopdf::Document, pages: &[PdfPageInput], tagged: &[Vec<usize>]) {
    use lopdf::{Dictionary, Object};
    if tagged.iter().all(Vec::is_empty) {
        return;
    }
    let page_ids: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    let root_id = doc.new_object_id();
    let mut kids = Vec::new();
    let mut parent_tree = Vec::new();
    let mut key = 0i64;
    for ((page, tags), &page_id) in pages.iter().zip(tagged).zip(&page_ids) {
        if tags.is_empty() {
            continue;
        }
        // One element per object; its id for every marked content it owns.
        let mut elements: std::collections::BTreeMap<usize, (lopdf::ObjectId, Vec<Object>)> =
            std::collections::BTreeMap::new();
        let mut by_mcid = Vec::with_capacity(tags.len());
        for (mcid, &object) in tags.iter().enumerate() {
            let entry = elements
                .entry(object)
                .or_insert_with(|| (doc.new_object_id(), Vec::new()));
            entry.1.push(Object::Integer(mcid as i64));
            by_mcid.push(Object::Reference(entry.0));
        }
        for (object, (id, mcids)) in elements {
            let Some(data) = page.content.object_data.get(object) else {
                continue;
            };
            let properties = data
                .properties
                .iter()
                .map(|(name, value)| {
                    Object::Dictionary(Dictionary::from_iter([
                        ("N", pdf_text_string(name)),
                        ("V", pdf_text_string(value)),
                    ]))
                })
                .collect();
            let attributes = Dictionary::from_iter([
                ("O", Object::Name(b"UserProperties".to_vec())),
                ("P", Object::Array(properties)),
            ]);
            let element = Dictionary::from_iter([
                ("Type", Object::Name(b"StructElem".to_vec())),
                ("S", Object::Name(b"Figure".to_vec())),
                ("T", pdf_text_string(&data.name)),
                ("P", Object::Reference(root_id)),
                ("Pg", Object::Reference(page_id)),
                ("K", Object::Array(mcids)),
                ("A", Object::Dictionary(attributes)),
            ]);
            doc.objects.insert(id, Object::Dictionary(element));
            kids.push(Object::Reference(id));
        }
        if let Ok(page) = doc.get_dictionary_mut(page_id) {
            page.set("StructParents", Object::Integer(key));
        }
        parent_tree.push(Object::Integer(key));
        parent_tree.push(Object::Array(by_mcid));
        key += 1;
    }
    let root = Dictionary::from_iter([
        ("Type", Object::Name(b"StructTreeRoot".to_vec())),
        ("K", Object::Array(kids)),
        (
            "ParentTree",
            Object::Dictionary(Dictionary::from_iter([("Nums", Object::Array(parent_tree))])),
        ),
        ("ParentTreeNextKey", Object::Integer(key)),
    ]);
    doc.objects.insert(root_id, Object::Dictionary(root));
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.set(
            "MarkInfo",
            Dictionary::from_iter([
                ("Marked", Object::Boolean(true)),
                ("UserProperties", Object::Boolean(true)),
            ]),
        );
        catalog.set("StructTreeRoot", Object::Reference(root_id));
    }
}

/// printpdf embeds the font programs uncompressed, tens of kilobytes a face
/// in every PDF; let them be Flate-compressed with the content streams. A
/// TrueType program records its decoded length (`/Length1`), as the format
/// asks of it.
pub(super) fn compress_font_programs(doc: &mut lopdf::Document) {
    fn collect(object: &lopdf::Object, programs: &mut Vec<(lopdf::ObjectId, bool)>) {
        match object {
            lopdf::Object::Dictionary(dict) => {
                for (key, value) in dict.iter() {
                    match (key.as_slice(), value) {
                        (b"FontFile2", lopdf::Object::Reference(id)) => {
                            programs.push((*id, true))
                        }
                        (b"FontFile3", lopdf::Object::Reference(id)) => {
                            programs.push((*id, false))
                        }
                        _ => collect(value, programs),
                    }
                }
            }
            lopdf::Object::Array(items) => {
                for item in items {
                    collect(item, programs);
                }
            }
            _ => {}
        }
    }
    let mut programs = Vec::new();
    for object in doc.objects.values() {
        collect(object, &mut programs);
    }
    for (id, truetype) in programs {
        if let Ok(stream) = doc
            .get_object_mut(id)
            .and_then(lopdf::Object::as_stream_mut)
        {
            if truetype && !stream.dict.has(b"Length1") {
                let length = stream.content.len() as i64;
                stream.dict.set("Length1", lopdf::Object::Integer(length));
            }
            stream.allows_compression = true;
        }
    }
}

/// What a link annotation opens.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkAction {
    /// A page of the same file, by its destination name.
    Destination(String),
    /// An address the viewer opens.
    Uri(String),
}

/// Where `area` of the content (page offset added) lies on the page, in
/// points: turned, scaled and rotated as the page is and cut to its clip
/// and paper. `None` for less than a point across.
fn page_rect_points(page: &PdfPageInput, area: [f64; 4]) -> Option<[f32; 4]> {
    let rect = page_area_points(page, area)?;
    (rect[2] - rect[0] >= 1.0 && rect[3] - rect[1] >= 1.0).then(|| rect.map(|v| v as f32))
}

/// The area a link on `area` answers to. A level or upright line covers next
/// to nothing across: its link is as wide there as a click needs.
fn link_rect_points(page: &PdfPageInput, area: [f64; 4]) -> Option<[f32; 4]> {
    const WIDTH: f64 = 4.0;
    let mut rect = page_area_points(page, area)?;
    let size = [rect[2] - rect[0], rect[3] - rect[1]];
    // Less than a point both ways is nothing to click.
    if size[0].max(size[1]) < 1.0 {
        return None;
    }
    let paper = [page.paper_w, page.paper_h].map(|side| side * MM_TO_PT as f64);
    for axis in 0..2 {
        if size[axis] < WIDTH {
            let middle = (rect[axis] + rect[axis + 2]) / 2.0;
            rect[axis] = (middle - WIDTH / 2.0).max(0.0);
            rect[axis + 2] = (middle + WIDTH / 2.0).min(paper[axis]);
        }
    }
    Some(rect.map(|v| v as f32))
}

/// [`page_rect_points`] however thin the area is; `None` for one off the page.
fn page_area_points(page: &PdfPageInput, area: [f64; 4]) -> Option<[f64; 4]> {
    let s = page.scale as f64;
    let k = MM_TO_PT as f64;
    let (paper_w, paper_h) = (page.paper_w, page.paper_h);
    // The page's own mapping: content turn, then page rotation and scale.
    let (cos, sin, tx, ty) = match page.rotation_deg {
        90 => (0.0, 1.0, paper_w, 0.0),
        180 => (-1.0, 0.0, paper_w, paper_h),
        270 => (0.0, -1.0, 0.0, paper_h),
        _ => (1.0, 0.0, 0.0, 0.0),
    };
    let mut turned = crate::output::plot::turned_bounds(page.content_rotation, area);
    if let Some((cx, cy, cw, ch)) = page.clip {
        turned = [
            turned[0].max(cx as f64),
            turned[1].max(cy as f64),
            turned[2].min((cx + cw) as f64),
            turned[3].min((cy + ch) as f64),
        ];
        if turned[2] < turned[0] || turned[3] < turned[1] {
            return None;
        }
    }
    let mut rect = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (x, y) in [
        (turned[0], turned[1]),
        (turned[2], turned[1]),
        (turned[2], turned[3]),
        (turned[0], turned[3]),
    ] {
        let px = (cos * s * x - sin * s * y + tx) * k;
        let py = (sin * s * x + cos * s * y + ty) * k;
        rect = [
            rect[0].min(px),
            rect[1].min(py),
            rect[2].max(px),
            rect[3].max(py),
        ];
    }
    let rect = [
        rect[0].max(0.0),
        rect[1].max(0.0),
        rect[2].min(paper_w * k),
        rect[3].min(paper_h * k),
    ];
    (rect[2] >= rect[0] && rect[3] >= rect[1]).then_some(rect)
}

/// The link annotations of a page: the area each linked object covers on
/// the page, in points (`[x0, y0, x1, y1]`), and what it opens. The area is
/// the object's plotted ink, or its own bounds where it plots none, mapped
/// to the page as the page draws it and cut to the plot window and sheet.
pub fn page_link_annotations(page: &PdfPageInput) -> Vec<([f32; 4], LinkAction)> {
    let content = &page.content;
    if content.links.is_empty() {
        return Vec::new();
    }
    let (ox, oy) = (page.offset_x, page.offset_y);
    let s = page.scale as f64;
    if !(s.is_finite() && s > 0.0) {
        return Vec::new();
    }
    let marker_h = page.paper_h / s;
    let wanted: std::collections::HashSet<document::Handle> = content
        .links
        .iter()
        .filter_map(|link| link.entity)
        .collect();
    let mut areas: std::collections::HashMap<document::Handle, [f64; 4]> =
        std::collections::HashMap::new();
    let mut add = |handle: document::Handle, [x0, y0, x1, y1]: [f64; 4]| {
        let area = areas.entry(handle).or_insert([x0, y0, x1, y1]);
        *area = [
            area[0].min(x0),
            area[1].min(y0),
            area[2].max(x1),
            area[3].max(y1),
        ];
    };
    for wire in content.wires.iter() {
        let Some(handle) = crate::scene::Scene::handle_from_wire_name(&wire.wire.name) else {
            continue;
        };
        if wanted.contains(&handle) {
            if let Some(bounds) = wire_sheet_bounds(&wire.wire, ox, oy, marker_h) {
                add(handle, bounds);
            }
        }
    }
    for hatch in content.hatches.iter().chain(&content.wipeouts) {
        if let Some(handle) = hatch.entity.filter(|handle| wanted.contains(handle)) {
            if let Some(bounds) = hatch_sheet_bounds(hatch, ox, oy) {
                add(handle, bounds);
            }
        }
    }
    let mut annotations = Vec::new();
    for link in &content.links {
        let area = link
            .entity
            .and_then(|handle| areas.get(&handle).copied())
            .or_else(|| {
                link.bounds
                    .map(|[x0, y0, x1, y1]| [x0 + ox, y0 + oy, x1 + ox, y1 + oy])
            });
        let Some(area) = area else {
            continue;
        };
        let action = match (&link.destination, link.url.trim()) {
            (Some(name), _) => LinkAction::Destination(name.clone()),
            (None, "") => continue,
            (None, url) => LinkAction::Uri(link_uri(url, link.is_web())),
        };
        let Some(rect) = link_rect_points(page, area) else {
            continue;
        };
        annotations.push((rect, action));
    }
    annotations
}

/// A link address as a URI: a web address as it is, a file as a relative
/// reference or a `file:` URI, with what a URI cannot hold %-escaped.
pub(super) fn link_uri(url: &str, web: bool) -> String {
    let url = if web {
        url.to_string()
    } else {
        let path = url.replace('\\', "/");
        if path.starts_with('/') {
            format!("file://{path}")
        } else if path.as_bytes().get(1) == Some(&b':') {
            // A Windows drive.
            format!("file:///{path}")
        } else {
            path
        }
    };
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Put the link annotations on their pages, and name the pages links reach
/// in the catalog's destination name tree.
pub fn install_links(
    doc: &mut lopdf::Document,
    annotations: Vec<(usize, [f32; 4], LinkAction)>,
    destinations: Vec<(usize, String)>,
) {
    use lopdf::{Dictionary, Object, StringFormat};
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    for (page, rect, action) in annotations {
        let Some(&page_id) = pages.get(page) else {
            continue;
        };
        let annotation = doc.add_object(link_annotation(rect, &action));
        if let Ok(page) = doc.get_dictionary_mut(page_id) {
            if !matches!(page.get(b"Annots"), Ok(Object::Array(_))) {
                page.set("Annots", Object::Array(Vec::new()));
            }
            if let Ok(Object::Array(list)) = page.get_mut(b"Annots") {
                list.push(Object::Reference(annotation));
            }
        }
    }
    let mut names: Vec<(String, lopdf::ObjectId)> = destinations
        .into_iter()
        .filter_map(|(page, name)| Some((name, *pages.get(page)?)))
        .collect();
    if names.is_empty() {
        return;
    }
    // A name tree lists its keys in order.
    names.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    names.dedup_by(|a, b| a.0 == b.0);
    let mut list = Vec::with_capacity(names.len() * 2);
    for (name, page) in names {
        list.push(Object::String(name.into_bytes(), StringFormat::Literal));
        list.push(Object::Array(vec![
            Object::Reference(page),
            Object::Name(b"Fit".to_vec()),
        ]));
    }
    let tree = Dictionary::from_iter([("Names", Object::Array(list))]);
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.set(
            "Names",
            Dictionary::from_iter([("Dests", Object::Dictionary(tree))]),
        );
    }
}

/// List the pages of a file of several by their layouts, as the viewer's
/// bookmarks, and open the file with that list showing. A published set
/// writes its own from its sheet titles.
pub(super) fn install_bookmarks(doc: &mut lopdf::Document, pages: &[PdfPageInput]) {
    use lopdf::{Dictionary, Object};
    if pages.len() < 2 {
        return;
    }
    let titled: Vec<(&str, lopdf::ObjectId)> = pages
        .iter()
        .zip(doc.get_pages().into_values())
        .filter_map(|(page, id)| Some((page.content.sheet_name.as_deref()?, id)))
        .collect();
    if titled.is_empty() {
        return;
    }
    let root = doc.new_object_id();
    let items: Vec<lopdf::ObjectId> = titled.iter().map(|_| doc.new_object_id()).collect();
    for (index, (title, page)) in titled.iter().enumerate() {
        let mut item = Dictionary::from_iter([
            ("Title", lopdf::text_string(title)),
            ("Parent", Object::Reference(root)),
            (
                "Dest",
                Object::Array(vec![Object::Reference(*page), Object::Name(b"Fit".to_vec())]),
            ),
        ]);
        if index > 0 {
            item.set("Prev", Object::Reference(items[index - 1]));
        }
        if let Some(next) = items.get(index + 1) {
            item.set("Next", Object::Reference(*next));
        }
        doc.set_object(items[index], item);
    }
    let outlines = Dictionary::from_iter([
        ("Type", Object::Name(b"Outlines".to_vec())),
        ("First", Object::Reference(items[0])),
        ("Last", Object::Reference(items[items.len() - 1])),
        ("Count", Object::Integer(items.len() as i64)),
    ]);
    doc.set_object(root, outlines);
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.set("Outlines", Object::Reference(root));
        catalog.set("PageMode", Object::Name(b"UseOutlines".to_vec()));
    }
}

/// Name the pages by their layouts, which a viewer shows in place of the
/// page numbers.
pub(super) fn install_page_labels(doc: &mut lopdf::Document, pages: &[PdfPageInput]) {
    use lopdf::{Dictionary, Object};
    if pages.iter().all(|page| page.content.sheet_name.is_none()) {
        return;
    }
    let mut numbers = Vec::with_capacity(pages.len() * 2);
    for (index, page) in pages.iter().enumerate() {
        let label = match page.content.sheet_name.as_deref() {
            Some(name) => Dictionary::from_iter([("P", pdf_text_string(name))]),
            None => Dictionary::from_iter([
                ("S", Object::Name(b"D".to_vec())),
                ("St", Object::Integer(index as i64 + 1)),
            ]),
        };
        numbers.push(Object::Integer(index as i64));
        numbers.push(Object::Dictionary(label));
    }
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.set("PageLabels", Dictionary::from_iter([("Nums", Object::Array(numbers))]));
    }
}

/// Give each page its scales (PDF 32000-1 §12.9): a viewer measures in
/// drawing units, and the page attached to a drawing comes in at its size.
pub(super) fn install_scales(doc: &mut lopdf::Document, pages: &[PdfPageInput]) {
    use lopdf::{Dictionary, Object, StringFormat};
    let name = |name: &str| Object::Name(name.as_bytes().to_vec());
    let text = |text: &str| Object::String(text.as_bytes().to_vec(), StringFormat::Literal);
    let ids: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
    for (page, id) in pages.iter().zip(ids) {
        let mm_per_unit = page.scale as f64;
        if !(mm_per_unit.is_finite() && mm_per_unit > 0.0) {
            continue;
        }
        let k = MM_TO_PT as f64;
        let mut viewports = Vec::new();
        for scale in &page.content.scales {
            let rect = match scale.area {
                None => Some([0.0, 0.0, (page.paper_w * k) as f32, (page.paper_h * k) as f32]),
                Some([x0, y0, x1, y1]) => {
                    let (ox, oy) = (page.offset_x, page.offset_y);
                    page_rect_points(page, [x0 + ox, y0 + oy, x1 + ox, y1 + oy])
                }
            };
            let per_mm = scale.ratio / mm_per_unit;
            let per_point = (per_mm * 25.4 / 72.0) as f32;
            let Some(rect) = rect.filter(|_| per_point.is_finite() && per_point > 0.0) else {
                continue;
            };
            let format = |unit: &str, factor: f32| {
                Object::Array(vec![Object::Dictionary(Dictionary::from_iter([
                    ("U", text(unit)),
                    ("C", Object::Real(factor)),
                    ("D", Object::Integer(1000)),
                ]))])
            };
            let area_unit = match scale.unit {
                "" => String::new(),
                unit => format!("sq {unit}"),
            };
            let measure = Dictionary::from_iter([
                ("Type", name("Measure")),
                ("Subtype", name("RL")),
                ("R", text(format!("1 mm = {} {}", trimmed(per_mm), scale.unit).trim_end())),
                ("X", format(scale.unit, per_point)),
                ("D", format(scale.unit, 1.0)),
                ("A", format(&area_unit, 1.0)),
            ]);
            viewports.push(Object::Dictionary(Dictionary::from_iter([
                ("Type", name("Viewport")),
                ("BBox", Object::Array(rect.map(Object::Real).to_vec())),
                ("Measure", Object::Dictionary(measure)),
            ])));
        }
        if viewports.is_empty() {
            continue;
        }
        if let Ok(dict) = doc.get_dictionary_mut(id) {
            dict.set("VP", Object::Array(viewports));
        }
    }
}

/// `value` to four significant digits, without trailing zeros.
fn trimmed(value: f64) -> String {
    let digits = (3 - value.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let text = format!("{value:.digits$}");
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    }
}

/// A link annotation over `rect` (points) without a border, opening `action`.
pub fn link_annotation(rect: [f32; 4], action: &LinkAction) -> lopdf::Dictionary {
    use lopdf::{Dictionary, Object, StringFormat};
    let action = match action {
        LinkAction::Destination(name) => Dictionary::from_iter([
            ("S", Object::Name(b"GoTo".to_vec())),
            (
                "D",
                Object::String(name.clone().into_bytes(), StringFormat::Literal),
            ),
        ]),
        LinkAction::Uri(uri) => Dictionary::from_iter([
            ("S", Object::Name(b"URI".to_vec())),
            (
                "URI",
                Object::String(uri.clone().into_bytes(), StringFormat::Literal),
            ),
        ]),
    };
    Dictionary::from_iter([
        ("Type", Object::Name(b"Annot".to_vec())),
        ("Subtype", Object::Name(b"Link".to_vec())),
        (
            "Rect",
            Object::Array(rect.iter().map(|&v| Object::Real(v)).collect()),
        ),
        ("Border", Object::Array(vec![0.into(), 0.into(), 0.into()])),
        ("H", Object::Name(b"I".to_vec())),
        ("A", Object::Dictionary(action)),
    ])
}
