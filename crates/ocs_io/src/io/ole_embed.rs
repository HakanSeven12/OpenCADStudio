// Embed a raster image inside the drawing itself as an OLE2FRAME entity.
//
// The IMAGE mechanism (RasterImage + ImageDefinition) stores only a file path,
// so a drawing copied to another machine loses its pictures. An OLE2FRAME
// instead carries the encoded raster inside an OLE compound file embedded in
// the entity data, so
// the .dwg is self-contained. document both builds the compound storage and
// reads it back, and the renderer already paints OLE2FRAMEs via
// ImageModel::from_ole2frame, so this module only packs and unpacks.

use std::io::Write as _;
use std::path::Path;

use document::compound_file::{
    BinaryRecord, CompoundEntry, CompoundFile, CompoundStorage, CompoundStream,
    CompoundStreamContent, StructuredStoragePayload,
};
use document::entities::{Ole2Frame, OleFrameEnvelope, OleObjectType};
use document::types::Vector3;

/// OLE compound-file stream holding OLE 1.0 native data. document's
/// presentation extractor looks here first; the body is the encoded raster
/// behind a 4-byte little-endian length.
const OLE10NATIVE: &str = "\u{1}Ole10Native";
/// The frame header kind of an embedded object, as saved drawings hold it.
const GEOMETRY_MARKER: u16 = 0x5580;
/// The 26 header bytes after the corners for an embedded object, as the
/// embedded frames of saved drawings hold them; the u32 at offset 16 is the
/// item type (1, embedded). ponytail: the first u32 varies per frame and is
/// not decoded, 0 here.
const EMBEDDED_HEADER: [u8; 26] = [
    0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0,
];
/// Encoded formats the extractor recognises by magic and every DWG consumer
/// can decode. Anything else is re-encoded as PNG before embedding.
const PORTABLE_FORMATS: [image::ImageFormat; 3] = [
    image::ImageFormat::Png,
    image::ImageFormat::Jpeg,
    image::ImageFormat::Bmp,
];

/// The system Insert Object window, opened on Create from File (links and
/// icons off). The chosen file, or `Err("Cancelled")`; choosing Create New
/// reports that a new object needs its own application.
#[cfg(target_os = "windows")]
pub fn insert_object_dialog() -> Result<std::path::PathBuf, String> {
    use windows_sys::Win32::System::Ole::{
        OleInitialize, OleUIInsertObjectW, IOF_DISABLEDISPLAYASICON, IOF_DISABLELINK,
        IOF_SELECTCREATEFROMFILE, OLEUIINSERTOBJECTW, OLEUI_OK,
    };
    // The window takes at most MAX_PATH characters.
    let mut file = vec![0u16; 260];
    // SAFETY: the window runs in this thread's own OLE apartment, which ends
    // with the thread; the structure and the file buffer outlive the call.
    unsafe {
        OleInitialize(std::ptr::null());
        let mut info: OLEUIINSERTOBJECTW = std::mem::zeroed();
        info.cbStruct = std::mem::size_of::<OLEUIINSERTOBJECTW>() as u32;
        info.dwFlags = IOF_SELECTCREATEFROMFILE | IOF_DISABLELINK | IOF_DISABLEDISPLAYASICON;
        info.lpszFile = file.as_mut_ptr();
        info.cchFile = file.len() as u32;
        // The window writes the chosen mode back into the structure.
        let result = OleUIInsertObjectW(std::ptr::addr_of_mut!(info));
        let from_file = info.dwFlags & IOF_SELECTCREATEFROMFILE != 0;
        // OLEUI_CANCEL is 2; anything else is the window's error code.
        if result == 2 {
            return Err("Cancelled".into());
        }
        if result != OLEUI_OK {
            return Err(format!("Insert Object window error {result}"));
        }
        if !from_file {
            return Err(crate::tr!("ole-props", "create-new"));
        }
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Ok(std::path::PathBuf::from(String::from_utf16_lossy(
        &file[..len],
    )))
}

/// A raster image prepared for embedding: encoded bytes plus the metadata the
/// placement prompts need.
#[derive(Clone, Debug, PartialEq)]
pub struct EmbeddedImage {
    /// Encoded raster bytes (PNG / JPEG / BMP as stored or re-encoded).
    pub bytes: Vec<u8>,
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// File name the picture came from — surfaces in prompts and properties.
    pub name: String,
    /// A document embedded whole (an OLE package); `bytes` is then the
    /// picture of it the drawing shows.
    pub source: Option<PackagedFile>,
}

/// A file carried whole inside an OLE package: its name and its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct PackagedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Kind of document carried inside an embedded OLE object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbeddedFileKind {
    /// Generic OLE 1.0 Packager payload (`\x01Ole10Native`).
    Package,
    /// Spreadsheet workbook (`.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods`, `.csv`).
    Spreadsheet,
    /// Word-processor document (`.docx`, `.doc`, `.odt`).
    Document,
    /// Presentation (`.pptx`, `.ppt`, `.odp`).
    Presentation,
}

/// An embedded file extracted from an `OLE2FRAME`, along with its kind.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedOleFile {
    pub file: PackagedFile,
    pub kind: EmbeddedFileKind,
}

impl EmbeddedImage {
    /// Prepare an image file for embedding. Recognised raster formats are
    /// stored as-is; anything else is decoded and re-encoded as PNG so the
    /// payload always stays renderable.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        Self::from_bytes(name, bytes)
    }

    /// Prepare already-read image bytes for embedding (web file handles).
    pub fn from_bytes(name: String, bytes: Vec<u8>) -> Result<Self, String> {
        crate::media::image_source::register_jpeg2000();
        // `guess_format` knows only the built-in formats (not hooked JPEG
        // 2000); whatever it cannot name goes through the decoder and becomes PNG.
        let portable = image::guess_format(&bytes)
            .is_ok_and(|format| PORTABLE_FORMATS.contains(&format));
        let encoded = if portable {
            bytes
        } else {
            encode_png(&bytes)?
        };
        let img = image::load_from_memory(&encoded).map_err(|e| e.to_string())?;
        let (pixel_width, pixel_height) = image::GenericImageView::dimensions(&img);
        Ok(Self {
            bytes: encoded,
            pixel_width,
            pixel_height,
            name,
            source: None,
        })
    }

    /// Embed the whole document. DOCX and spreadsheet files can use a file card
    /// when a first-page preview is unavailable.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_document(path: &Path) -> Result<Self, String> {
        Self::from_document_with_preview(path, render_first_page)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn from_document_with_preview(
        path: &Path,
        preview: impl FnOnce(&Path) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("document")
            .to_string();
        let allows_file_card = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
            ext.eq_ignore_ascii_case("docx")
                || ext.eq_ignore_ascii_case("xlsx")
                || ext.eq_ignore_ascii_case("xlsm")
                || ext.eq_ignore_ascii_case("xlsb")
                || ext.eq_ignore_ascii_case("xls")
                || ext.eq_ignore_ascii_case("ods")
        });
        let mut embedded =
            match preview(path).and_then(|picture| Self::from_bytes(name.clone(), picture)) {
                Ok(image) => image,
                Err(error) if allows_file_card => {
                    log::info!("Using a file card for {name}: {error}");
                    Self::from_bytes(name.clone(), document_card(&name)?)?
                }
                Err(error) => return Err(error),
            };
        embedded.source = Some(PackagedFile { name, bytes });
        Ok(embedded)
    }

    /// Width : height aspect ratio; a degenerate height falls back to square.
    pub fn aspect(&self) -> f64 {
        if self.pixel_height == 0 {
            1.0
        } else {
            self.pixel_width as f64 / self.pixel_height as f64
        }
    }
}

/// A saved OLE presentation that visibly identifies the file when the page
/// itself could not be rendered.
#[cfg(not(target_arch = "wasm32"))]
fn document_card(name: &str) -> Result<Vec<u8>, String> {
    let mut label: String = name
        .chars()
        .filter(|ch| !ch.is_control())
        .take(38)
        .collect();
    if name.chars().count() > 38 {
        label.push('…');
    }
    let label = label
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let unavailable = crate::tr!("ole-props", "preview-unavailable")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="520" height="104">
<rect width="520" height="104" rx="8" fill="#fff"/>
<rect x="2" y="2" width="516" height="100" rx="7" fill="none" stroke="#8c99aa" stroke-width="2"/>
<path d="M20 19h36l16 16v50H20z" fill="#2456a6"/>
<path d="M56 19v16h16M31 47h30M31 57h30M31 67h24" stroke="#fff" stroke-width="2" fill="none"/>
<text x="90" y="46" font-family="sans-serif" font-size="17" fill="#192534">{label}</text>
<text x="90" y="73" font-family="sans-serif" font-size="13" fill="#39495d">{unavailable}</text>
</svg>"##
    );
    let options = resvg::usvg::Options {
        fontdb: ocs_model::text::sysfont::fontdb_snapshot(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &options).map_err(|error| error.to_string())?;
    let mut pixels =
        resvg::tiny_skia::Pixmap::new(520, 104).ok_or("Cannot allocate OLE preview")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixels.as_mut(),
    );
    pixels.encode_png().map_err(|error| error.to_string())
}

fn encode_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(png.into_inner())
}

/// World-space corners for a picture placed with its bottom-left corner at
/// `origin`, extending `width` right and `width / aspect` up — the same
/// rectangle the IMAGE command previews.
pub fn corners_from_placement(origin: Vector3, width: f64, aspect: f64) -> (Vector3, Vector3) {
    let width = width.max(1e-6);
    let height = width / aspect.max(1e-6);
    (
        Vector3::new(origin.x, origin.y + height, origin.z),
        Vector3::new(origin.x + width, origin.y, origin.z),
    )
}

/// Build an empty embedded OLE2FRAME spanning `upper_left` → `lower_right` in
/// world space, with no storage payload yet (used as an immediate placeholder
/// while a picture is read and decoded off the UI thread).
pub fn build_placeholder_ole(upper_left: Vector3, lower_right: Vector3) -> Ole2Frame {
    let mut ole = Ole2Frame::new();
    ole.ole_object_type = OleObjectType::Embedded;
    ole.source_application = "OpenCADStudio".to_string();
    ole.upper_left_corner = upper_left;
    ole.lower_right_corner = lower_right;
    ole.envelope = OleFrameEnvelope::Geometry {
        marker: GEOMETRY_MARKER,
        upper_right: Vector3::new(lower_right.x, upper_left.y, upper_left.z),
        lower_left: Vector3::new(upper_left.x, lower_right.y, lower_right.z),
        extension_records: BinaryRecord::split(&EMBEDDED_HEADER, 4096),
    };
    ole
}

/// Pack `image` into an OLE2FRAME spanning `upper_left` → `lower_right` in
/// world space. A picture rides in an `\x01Ole10Native` stream as OLE 1.0
/// native data behind the geometry envelope document writes around it, and is
/// a static metafile that draws it to other programs; a document is an OLE
/// package with the picture as its presentation.
pub fn build_embedded_ole(
    image: &EmbeddedImage,
    upper_left: Vector3,
    lower_right: Vector3,
) -> Ole2Frame {
    embedded_ole(image, upper_left, lower_right).0
}

/// [`build_embedded_ole`], and whether other programs draw the picture with
/// fewer pixels than it has.
pub(super) fn embedded_ole(
    image: &EmbeddedImage,
    upper_left: Vector3,
    lower_right: Vector3,
) -> (Ole2Frame, bool) {
    let stream = |name: &str, data: &[u8]| {
        CompoundEntry::Stream(CompoundStream {
            name: name.to_string(),
            class_id: [0; 16],
            state_bits: 0,
            creation_time: 0,
            modified_time: 0,
            content: CompoundStreamContent::Binary(BinaryRecord::split(data, 4096)),
        })
    };
    let raster = image::guess_format(&image.bytes).is_ok();
    let mut coarser = false;
    let (class_id, entries) = match &image.source {
        Some(file) => (
            CLSID_PACKAGE,
            vec![
                stream(OLE_STREAM, &ole_stream()),
                stream(COMP_OBJ, &comp_obj()),
                stream(OLE10NATIVE, &package_native(file)),
                stream(OLE_PRES, &presentation_dib(image)),
            ],
        ),
        None => {
            // OLE 1.0 native: 4-byte little-endian payload length, then the raster.
            let mut native = Vec::with_capacity(4 + image.bytes.len());
            let _ = native.write(&(image.bytes.len() as u32).to_le_bytes());
            native.extend_from_slice(&image.bytes);
            let mut entries = vec![stream(OLE10NATIVE, &native)];
            // Other programs draw the metafile of the class, and an empty
            // frame without one. A picture that is a metafile itself is drawn
            // from the native data, here only.
            if raster {
                entries.push(stream(OLE_STREAM, &ole_stream()));
                let contents;
                (contents, coarser) = metafile_contents(image, METAFILE_LIMIT);
                entries.push(stream(CONTENTS, &contents));
                (CLSID_STATIC_METAFILE, entries)
            } else {
                ([0; 16], entries)
            }
        }
    };

    let file = CompoundFile {
        minor_version: 0x003E,
        major_version: 3,
        transaction_signature: 0,
        root: CompoundStorage {
            name: "Root Entry".to_string(),
            class_id,
            state_bits: 0,
            creation_time: 0,
            modified_time: 0,
            entries,
        },
    };

    let mut ole = build_placeholder_ole(upper_left, lower_right);
    // A frame left at 0, monochrome, prints in black and white elsewhere.
    ole.lock_aspect = PLOT_HIGH_GRAPHICS;
    if class_id == CLSID_STATIC_METAFILE {
        ole.ole_object_type = OleObjectType::Static;
    }
    ole.storage = StructuredStoragePayload {
        leading_records: Vec::new(),
        compound_file: Some(file),
        trailing_records: Vec::new(),
    };
    (ole, coarser)
}

/// CLSID_Package {0003000C-0000-0000-C000-000000000046}, the system's
/// packager: it opens the packaged file with the program for its type.
const CLSID_PACKAGE: [u8; 16] = [
    0x0C, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];
/// CLSID_Picture_EnhMetafile {00000319-0000-0000-C000-000000000046}, the class
/// the system gives a pasted enhanced metafile. It draws itself from its
/// `CONTENTS` with no program behind it. A picture of no class shows on the
/// screen of AutoCAD but is missing from its plots, and a static bitmap loses
/// its colours there: it is made smaller by joining pixels, not by averaging
/// them.
const CLSID_STATIC_METAFILE: [u8; 16] = [
    0x19, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];
/// AutoCAD draws nothing of a static object whose picture takes over 20 MiB.
pub(super) const METAFILE_LIMIT: usize = 20_900_000;
/// The plot quality (DXF 73) for photographs.
const PLOT_HIGH_GRAPHICS: u8 = 2;
const OLE_STREAM: &str = "\u{1}Ole";
const COMP_OBJ: &str = "\u{1}CompObj";
const OLE_PRES: &str = "\u{2}OlePres000";
const CONTENTS: &str = "CONTENTS";

/// The `\x01Ole` stream (MS-OLEDS 2.3.3) of an embedded object.
fn ole_stream() -> Vec<u8> {
    let mut out = 0x0200_0001u32.to_le_bytes().to_vec();
    out.extend_from_slice(&[0; 16]);
    out
}

/// The `\x01CompObj` stream (MS-OLEDS 2.3.8) naming the packager.
fn comp_obj() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0xFFFE_0001u32.to_le_bytes());
    out.extend_from_slice(&0x0000_0A03u32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&CLSID_PACKAGE);
    let ansi = |out: &mut Vec<u8>, text: &str| {
        out.extend_from_slice(&(text.len() as u32 + 1).to_le_bytes());
        out.extend_from_slice(text.as_bytes());
        out.push(0);
    };
    ansi(&mut out, "Package");
    // No clipboard format.
    out.extend_from_slice(&0u32.to_le_bytes());
    ansi(&mut out, "Package");
    out
}

/// A file name as the package's ANSI strings take it.
fn ansi_name(name: &str) -> Vec<u8> {
    name.chars()
        .map(|c| if c.is_ascii() && c != '\0' { c as u8 } else { b'_' })
        .collect()
}

/// The packager's native data: its size, then the label, the file's path,
/// the path it is unpacked to, and the file's bytes.
fn package_native(file: &PackagedFile) -> Vec<u8> {
    let name = ansi_name(&file.name);
    let mut body = 2u16.to_le_bytes().to_vec();
    for _ in 0..2 {
        body.extend_from_slice(&name);
        body.push(0);
    }
    body.extend_from_slice(&[0, 0, 3, 0]);
    body.extend_from_slice(&(name.len() as u32 + 1).to_le_bytes());
    body.extend_from_slice(&name);
    body.push(0);
    body.extend_from_slice(&(file.bytes.len() as u32).to_le_bytes());
    body.extend_from_slice(&file.bytes);
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend(body);
    out
}

/// The file an OLE object packages, read back from its native data.
pub fn packaged_file(ole: &Ole2Frame) -> Option<PackagedFile> {
    let file = ole.storage.compound_file.as_ref()?;
    let native = file.root.entries.iter().find_map(|entry| match entry {
        CompoundEntry::Stream(stream) if stream.name == OLE10NATIVE => {
            Some(stream.content.encode())
        }
        _ => None,
    })?;
    let body = native.get(4..)?;
    if body.get(..2)? != [2, 0] {
        return None;
    }
    let mut at = 2usize;
    let z_string = |at: &mut usize| -> Option<Vec<u8>> {
        let rel_end = body.get(*at..)?.iter().position(|b| *b == 0)?;
        let end = at.checked_add(rel_end)?;
        let text = body.get(*at..end)?.to_vec();
        *at = end.checked_add(1)?;
        Some(text)
    };
    let label = z_string(&mut at)?;
    z_string(&mut at)?;
    at = at.checked_add(4)?;
    let u32_at = |at: usize| -> Option<usize> {
        let end = at.checked_add(4)?;
        let raw = u32::from_le_bytes(body.get(at..end)?.try_into().ok()?);
        usize::try_from(raw).ok()
    };
    let path_len = u32_at(at)?;
    at = at.checked_add(4)?.checked_add(path_len)?;
    let size = u32_at(at)?;
    let data_start = at.checked_add(4)?;
    let data_end = data_start.checked_add(size)?;
    let bytes = body.get(data_start..data_end)?.to_vec();
    // The packager writes the name in the ANSI code page.
    let name = String::from_utf8(label).unwrap_or_else(|error| {
        encoding_rs::WINDOWS_1252
            .decode_without_bom_handling(error.as_bytes())
            .0
            .into_owned()
    });
    Some(PackagedFile { name, bytes })
}

/// The format of the picture an embedded image keeps, told by its first bytes.
pub fn embedded_picture_format(ole: &Ole2Frame) -> Option<image::ImageFormat> {
    let root = &ole.storage.compound_file.as_ref()?.root;
    let mut head = [0u8; 16];
    match &find_stream(root, OLE10NATIVE)?.content {
        CompoundStreamContent::Binary(records) => {
            BinaryRecordsReader::new(records).read_exact_at(4, &mut head)?;
        }
        other => head.copy_from_slice(other.encode().get(4..20)?),
    }
    image::guess_format(&head).ok()
}

/// The picture an embedded image keeps, as a file again.
pub fn embedded_picture(ole: &Ole2Frame) -> Option<PackagedFile> {
    let extension = embedded_picture_format(ole)?.extensions_str().first()?;
    let root = &ole.storage.compound_file.as_ref()?.root;
    let bytes = find_stream(root, OLE10NATIVE)?.content.encode().get(4..)?.to_vec();
    Some(PackagedFile { name: format!("image.{extension}"), bytes })
}

fn classify_extension(name: &str) -> EmbeddedFileKind {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("xlsx" | "xlsm" | "xlsb" | "xls" | "ods" | "csv" | "tsv") => {
            EmbeddedFileKind::Spreadsheet
        }
        Some("docx" | "doc" | "odt") => EmbeddedFileKind::Document,
        Some("pptx" | "ppt" | "odp") => EmbeddedFileKind::Presentation,
        _ => EmbeddedFileKind::Package,
    }
}

fn find_stream<'a>(storage: &'a CompoundStorage, name: &str) -> Option<&'a CompoundStream> {
    storage.entries.iter().find_map(|entry| match entry {
        CompoundEntry::Stream(stream) if stream.name.eq_ignore_ascii_case(name) => Some(stream),
        _ => None,
    })
}

fn ascii_contains_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn classify_zip_package(bytes: &[u8]) -> Option<(&'static str, EmbeddedFileKind)> {
    classify_zip_package_reader(std::io::Cursor::new(bytes))
}

fn classify_zip_package_reader<R: std::io::Read + std::io::Seek>(
    reader: R,
) -> Option<(&'static str, EmbeddedFileKind)> {
    let mut archive = zip::ZipArchive::new(reader).ok()?;
    let mut has_xl = false;
    let mut has_xl_bin = false;
    let mut has_vba = false;
    let mut has_word = false;
    let mut has_ppt = false;
    let mut mimetype_text = None;

    for idx in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let name = raw_name.to_ascii_lowercase();
        if name == "xl/workbook.bin" {
            has_xl_bin = true;
        } else if name == "xl/vbaproject.bin" {
            has_vba = true;
        } else if name == "xl/workbook.xml" || name.starts_with("xl/") {
            has_xl = true;
        } else if name == "word/document.xml" || name.starts_with("word/") {
            has_word = true;
        } else if name == "ppt/presentation.xml" || name.starts_with("ppt/") {
            has_ppt = true;
        } else if name == "mimetype" {
            use std::io::Read as _;
            let mut buf = String::new();
            let _ = (&mut entry).take(256).read_to_string(&mut buf);
            mimetype_text = Some(buf);
        }
    }

    if has_xl_bin {
        return Some(("ole_workbook.xlsb", EmbeddedFileKind::Spreadsheet));
    }
    if has_xl && has_vba {
        return Some(("ole_workbook.xlsm", EmbeddedFileKind::Spreadsheet));
    }
    if has_xl {
        return Some(("ole_workbook.xlsx", EmbeddedFileKind::Spreadsheet));
    }
    if has_word {
        return Some(("ole_document.docx", EmbeddedFileKind::Document));
    }
    if has_ppt {
        return Some(("ole_presentation.pptx", EmbeddedFileKind::Presentation));
    }
    if let Some(mime) = mimetype_text {
        if mime.contains("oasis.opendocument.spreadsheet") {
            return Some(("ole_workbook.ods", EmbeddedFileKind::Spreadsheet));
        }
        if mime.contains("oasis.opendocument.text") {
            return Some(("ole_document.odt", EmbeddedFileKind::Document));
        }
        if mime.contains("oasis.opendocument.presentation") {
            return Some(("ole_presentation.odp", EmbeddedFileKind::Presentation));
        }
    }
    None
}

/// Zero-copy `Read + Seek` view over `BinaryRecord` chunks so ZIP headers and
/// OLE packager headers can be inspected without copying the whole stream.
struct BinaryRecordsReader<'a> {
    records: &'a [BinaryRecord],
    total_len: u64,
    pos: u64,
}

impl<'a> BinaryRecordsReader<'a> {
    fn new(records: &'a [BinaryRecord]) -> Self {
        let total_len = records.iter().map(|r| r.data.len() as u64).sum();
        Self {
            records,
            total_len,
            pos: 0,
        }
    }

    fn byte_at(&self, offset: usize) -> Option<u8> {
        let mut remaining = offset;
        for record in self.records {
            if remaining < record.data.len() {
                return Some(record.data[remaining]);
            }
            remaining -= record.data.len();
        }
        None
    }

    fn read_exact_at(&self, offset: usize, out: &mut [u8]) -> Option<()> {
        let end = offset.checked_add(out.len())?;
        if end as u64 > self.total_len {
            return None;
        }
        let mut cur_offset = offset;
        let mut written = 0;
        for record in self.records {
            if written == out.len() {
                break;
            }
            if cur_offset >= record.data.len() {
                cur_offset -= record.data.len();
                continue;
            }
            let avail = record.data.len() - cur_offset;
            let take = avail.min(out.len() - written);
            out[written..written + take].copy_from_slice(&record.data[cur_offset..cur_offset + take]);
            written += take;
            cur_offset = 0;
        }
        (written == out.len()).then_some(())
    }
}

impl std::io::Read for BinaryRecordsReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.total_len || buf.is_empty() {
            return Ok(0);
        }
        let mut skip = self.pos;
        let mut written = 0;
        for record in self.records {
            if written == buf.len() {
                break;
            }
            let rec_len = record.data.len() as u64;
            if skip >= rec_len {
                skip -= rec_len;
                continue;
            }
            let start = skip as usize;
            let take = (record.data.len() - start).min(buf.len() - written);
            buf[written..written + take].copy_from_slice(&record.data[start..start + take]);
            written += take;
            skip = 0;
        }
        self.pos += written as u64;
        Ok(written)
    }
}

impl std::io::Seek for BinaryRecordsReader<'_> {
    fn seek(&mut self, style: std::io::SeekFrom) -> std::io::Result<u64> {
        let next = match style {
            std::io::SeekFrom::Start(offset) => Some(offset),
            std::io::SeekFrom::End(delta) => self.total_len.checked_add_signed(delta),
            std::io::SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        }
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid seek to a negative or overflowing position",
            )
        })?;
        self.pos = next;
        Ok(next)
    }
}

fn packaged_header_valid(
    total_len: usize,
    mut byte_at: impl FnMut(usize) -> Option<u8>,
    mut u32_at: impl FnMut(usize) -> Option<usize>,
) -> bool {
    let Some(body_len) = total_len.checked_sub(4) else {
        return false;
    };
    if body_len < 2 || byte_at(4) != Some(2) || byte_at(5) != Some(0) {
        return false;
    }
    let mut at = 2usize;
    let skip_z_string = |at: &mut usize, byte_at: &mut dyn FnMut(usize) -> Option<u8>| -> bool {
        let mut cur = *at;
        while cur < body_len {
            if byte_at(4 + cur) == Some(0) {
                *at = cur + 1;
                return true;
            }
            cur += 1;
        }
        false
    };
    if !skip_z_string(&mut at, &mut byte_at) || !skip_z_string(&mut at, &mut byte_at) {
        return false;
    }
    let Some(next) = at.checked_add(4) else {
        return false;
    };
    at = next;
    let Some(path_len) = u32_at(4 + at) else {
        return false;
    };
    let Some(next) = at.checked_add(4).and_then(|v| v.checked_add(path_len)) else {
        return false;
    };
    at = next;
    let Some(size) = u32_at(4 + at) else {
        return false;
    };
    let Some(data_end) = at.checked_add(4).and_then(|v| v.checked_add(size)) else {
        return false;
    };
    data_end <= body_len
}

fn has_packaged_file(ole: &Ole2Frame) -> bool {
    let Some(file) = ole.storage.compound_file.as_ref() else {
        return false;
    };
    let Some(stream) = file.root.entries.iter().find_map(|entry| match entry {
        CompoundEntry::Stream(stream) if stream.name == OLE10NATIVE => Some(stream),
        _ => None,
    }) else {
        return false;
    };
    match &stream.content {
        CompoundStreamContent::Binary(records) => {
            let reader = BinaryRecordsReader::new(records);
            let Ok(total_len) = usize::try_from(reader.total_len) else {
                return false;
            };
            packaged_header_valid(
                total_len,
                |idx| reader.byte_at(idx),
                |idx| {
                    let mut raw = [0u8; 4];
                    reader.read_exact_at(idx, &mut raw)?;
                    usize::try_from(u32::from_le_bytes(raw)).ok()
                },
            )
        }
        _ => {
            let bytes = stream.content.encode();
            packaged_header_valid(
                bytes.len(),
                |idx| bytes.get(idx).copied(),
                |idx| {
                    let raw: [u8; 4] = bytes.get(idx..idx + 4)?.try_into().ok()?;
                    usize::try_from(u32::from_le_bytes(raw)).ok()
                },
            )
        }
    }
}

fn has_known_zip_package<R: std::io::Read + std::io::Seek>(reader: R) -> bool {
    let Ok(mut archive) = zip::ZipArchive::new(reader) else {
        return false;
    };
    for idx in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let name = raw_name.to_ascii_lowercase();
        if name == "xl/workbook.bin"
            || name == "xl/workbook.xml"
            || name.starts_with("xl/")
            || name == "word/document.xml"
            || name.starts_with("word/")
            || name == "ppt/presentation.xml"
            || name.starts_with("ppt/")
        {
            return true;
        }
        if name == "mimetype" {
            use std::io::Read as _;
            let mut buf = String::new();
            let _ = (&mut entry).take(256).read_to_string(&mut buf);
            if buf.contains("oasis.opendocument.spreadsheet")
                || buf.contains("oasis.opendocument.text")
                || buf.contains("oasis.opendocument.presentation")
            {
                return true;
            }
        }
    }
    false
}

/// Fast, allocation-minimal check matching `extract_ole_file(ole).is_some()`.
///
/// Used by UI hot paths (such as the right-click context menu, which rebuilds
/// every frame while open) so large embedded Office files are not copied into a
/// contiguous `Vec<u8>` on every frame.
pub fn has_extractable_ole_file(ole: &Ole2Frame) -> bool {
    if has_packaged_file(ole) {
        return true;
    }

    let Some(compound) = ole.storage.compound_file.as_ref() else {
        return false;
    };

    if let Some(pkg) = find_stream(&compound.root, "Package") {
        let src = ole.source_application.as_bytes();
        if ascii_contains_ci(src, b"excel")
            || ascii_contains_ci(src, b"word")
            || ascii_contains_ci(src, b"powerpoint")
        {
            return true;
        }
        if let Some(comp_obj) = find_stream(&compound.root, COMP_OBJ) {
            let comp_obj_bytes = comp_obj.content.encode();
            if ascii_contains_ci(&comp_obj_bytes, b"excel")
                || ascii_contains_ci(&comp_obj_bytes, b"word")
                || ascii_contains_ci(&comp_obj_bytes, b"powerpoint")
            {
                return true;
            }
        }
        return match &pkg.content {
            CompoundStreamContent::Binary(records) => {
                has_known_zip_package(BinaryRecordsReader::new(records))
            }
            _ => has_known_zip_package(std::io::Cursor::new(pkg.content.encode())),
        };
    }

    find_stream(&compound.root, "Workbook").is_some()
        || find_stream(&compound.root, "Book").is_some()
        || find_stream(&compound.root, "WordDocument").is_some()
        || find_stream(&compound.root, "PowerPoint Document").is_some()
}

/// Extract an embedded document, spreadsheet, presentation, or packaged file
/// from an `OLE2FRAME`.
///
/// Supports:
/// 1. OLE 1.0 Packager payloads (`\x01Ole10Native`).
/// 2. Modern OOXML / OpenDocument Office files stored in a `Package` stream.
/// 3. Classic BIFF8 compound documents (`Workbook`/`Book`, `WordDocument`,
///    `PowerPoint Document`) stored directly as streams inside the compound file.
pub fn extract_ole_file(ole: &Ole2Frame) -> Option<ExtractedOleFile> {
    if let Some(file) = packaged_file(ole) {
        let kind = classify_extension(&file.name);
        return Some(ExtractedOleFile { file, kind });
    }

    let compound = ole.storage.compound_file.as_ref()?;
    if let Some(pkg) = find_stream(&compound.root, "Package") {
        let bytes = pkg.content.encode();
        if let Some((name, kind)) = classify_zip_package(&bytes) {
            return Some(ExtractedOleFile {
                file: PackagedFile {
                    name: name.to_string(),
                    bytes,
                },
                kind,
            });
        }
        let comp_obj_bytes = find_stream(&compound.root, COMP_OBJ)
            .map(|s| s.content.encode())
            .unwrap_or_default();
        let src = ole.source_application.as_bytes();
        let hint = if ascii_contains_ci(src, b"excel")
            || ascii_contains_ci(&comp_obj_bytes, b"excel")
        {
            Some(("ole_workbook.xlsx", EmbeddedFileKind::Spreadsheet))
        } else if ascii_contains_ci(src, b"word") || ascii_contains_ci(&comp_obj_bytes, b"word") {
            Some(("ole_document.docx", EmbeddedFileKind::Document))
        } else if ascii_contains_ci(src, b"powerpoint")
            || ascii_contains_ci(&comp_obj_bytes, b"powerpoint")
        {
            Some(("ole_presentation.pptx", EmbeddedFileKind::Presentation))
        } else {
            None
        };
        if let Some((name, kind)) = hint {
            return Some(ExtractedOleFile {
                file: PackagedFile {
                    name: name.to_string(),
                    bytes,
                },
                kind,
            });
        }
        return None;
    }

    if find_stream(&compound.root, "Workbook").is_some()
        || find_stream(&compound.root, "Book").is_some()
    {
        return Some(ExtractedOleFile {
            file: PackagedFile {
                name: "ole_workbook.xls".to_string(),
                bytes: compound.encode(),
            },
            kind: EmbeddedFileKind::Spreadsheet,
        });
    }

    if find_stream(&compound.root, "WordDocument").is_some() {
        return Some(ExtractedOleFile {
            file: PackagedFile {
                name: "ole_document.doc".to_string(),
                bytes: compound.encode(),
            },
            kind: EmbeddedFileKind::Document,
        });
    }

    if find_stream(&compound.root, "PowerPoint Document").is_some() {
        return Some(ExtractedOleFile {
            file: PackagedFile {
                name: "ole_presentation.ppt".to_string(),
                bytes: compound.encode(),
            },
            kind: EmbeddedFileKind::Presentation,
        });
    }

    None
}

/// The picture on white paper: a DIB has no see-through pixels, and the
/// colour behind them is often black.
fn opaque(bytes: &[u8]) -> image::RgbImage {
    let Ok(picture) = image::load_from_memory(bytes) else {
        return image::RgbImage::default();
    };
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let mut picture = picture.into_rgba8();
    super::image_store::on_white(&mut picture);
    image::DynamicImage::ImageRgba8(picture).into_rgb8()
}

/// The colours of the picture when an indexed DIB can hold them all. A scanned
/// drawing then takes a bit or a byte per pixel in place of three bytes.
fn few_colours(rgb: &image::RgbImage) -> Option<Vec<[u8; 3]>> {
    let mut colours = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut last = None;
    for pixel in rgb.pixels() {
        if last != Some(pixel.0) && seen.insert(pixel.0) {
            if colours.len() == 256 {
                return None;
            }
            colours.push(pixel.0);
        }
        last = Some(pixel.0);
    }
    Some(colours)
}

/// A picture as a device-independent bitmap: the header with the colour table,
/// and the rows.
fn dib(rgb: &image::RgbImage) -> (Vec<u8>, Vec<u8>) {
    let (width, height) = rgb.dimensions();
    let colours = few_colours(rgb).unwrap_or_default();
    let bits: usize = match colours.len() {
        0 => 24,
        1..=2 => 1,
        3..=16 => 4,
        _ => 8,
    };
    let stride = (width as usize * bits).div_ceil(32) * 4;
    let mut head = Vec::with_capacity(40 + 4 * colours.len());
    put(&mut head, &[40, width, height, 1 | (bits as u32) << 16, 0]);
    put(&mut head, &[(stride * height as usize) as u32, 3780, 3780, colours.len() as u32, 0]);
    for [red, green, blue] in &colours {
        head.extend_from_slice(&[*blue, *green, *red, 0]);
    }
    let index: std::collections::HashMap<[u8; 3], u8> =
        colours.iter().zip(0..=u8::MAX).map(|(colour, k)| (*colour, k)).collect();
    // Rows bottom up: indices, high bits first, or blue, green, red.
    let mut last = ([0; 3], index.get(&[0; 3]).copied().unwrap_or(0));
    let mut rows = vec![0; stride * height as usize];
    for (line, row) in rows.chunks_exact_mut(stride.max(1)).zip(rgb.rows().rev()) {
        for (x, pixel) in row.enumerate() {
            if bits == 24 {
                line[x * 3..x * 3 + 3].copy_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                continue;
            }
            if last.0 != pixel.0 {
                last = (pixel.0, index[&pixel.0]);
            }
            line[x * bits / 8] |= last.1 << (8 - bits - x * bits % 8);
        }
    }
    (head, rows)
}

fn put(out: &mut Vec<u8>, values: &[u32]) {
    out.extend(values.iter().flat_map(|value| value.to_le_bytes()));
}

/// Hundredths of a millimetre at 96 pixels per inch.
fn himetric(pixels: u32) -> u32 {
    pixels * 2540 / 96
}

/// The `\x02OlePres000` stream (MS-OLEDS 2.3.4) of a package: its picture as a
/// CF_DIB.
fn presentation_dib(image: &EmbeddedImage) -> Vec<u8> {
    let rgb = opaque(&image.bytes);
    let (width, height) = rgb.dimensions();
    let (head, rows) = dib(&rgb);
    let mut out = Vec::with_capacity(40 + head.len() + rows.len());
    // CF_DIB, no target device, content aspect, any index.
    put(&mut out, &[0xFFFF_FFFF, 8, 4, 1, 0xFFFF_FFFF, 0, 0]);
    put(&mut out, &[himetric(width), himetric(height), (head.len() + rows.len()) as u32]);
    out.extend(head);
    out.extend(rows);
    out
}

/// The `CONTENTS` stream of a static metafile: the size and a copy of the
/// metafile's header, then the metafile. It draws the picture with averaged
/// pixels; `true` for a coarser copy of one that takes over `limit` bytes.
fn metafile_contents(image: &EmbeddedImage, limit: usize) -> (Vec<u8>, bool) {
    let mut rgb = opaque(&image.bytes);
    let (width, height) = rgb.dimensions();
    let (mut head, mut rows) = dib(&rgb);
    if rows.len() > limit {
        // Averages of greys are greys, which take a byte.
        let grey = rgb.pixels().all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]);
        let (columns, lines) = within([width, height], if grey { 8 } else { 24 }, limit);
        rgb = image::imageops::resize(&rgb, columns, lines, image::imageops::FilterType::Triangle);
        (head, rows) = dib(&rgb);
    }
    let (columns, lines) = rgb.dimensions();
    drop(rgb);
    let [right, bottom] = [width, height].map(|pixels| pixels.saturating_sub(1));
    let (head_size, size) = (head.len() as u32, rows.len() as u32);
    // SETSTRETCHBLTMODE to HALFTONE and the brush origin it asks for.
    let mut records = Vec::new();
    put(&mut records, &[21, 12, 4, 13, 16, 0, 0]);
    // STRETCHDIBITS: the bounds, then both corners at the origin.
    put(&mut records, &[81, 80 + head_size + size, 0, 0, right, bottom, 0, 0, 0, 0]);
    put(&mut records, &[columns, lines, 80, head_size, 80 + head_size, size]);
    put(&mut records, &[0, 0x00CC_0020, width, height]);
    records.extend(head);
    let mut out = Vec::with_capacity(4 + 2 * 88 + records.len() + rows.len() + 20);
    put(&mut out, &[88]);
    for _ in 0..2 {
        put(&mut out, &[1, 88, 0, 0, right, bottom, 0, 0, himetric(width), himetric(height)]);
        // " EMF", its version, bytes, records and handles; no text or palette.
        put(&mut out, &[0x464D_4520, 0x10000, 88 + records.len() as u32 + size + 20, 5, 1, 0, 0, 0]);
        // A device of 96 pixels per inch: its pixels and millimetres.
        put(&mut out, &[1920, 1440, 508, 381]);
    }
    out.extend(records);
    out.extend(rows);
    put(&mut out, &[14, 20, 0, 16, 20]);
    (out, (columns, lines) != (width, height))
}

/// The most pixels of the same shape whose rows take up to `limit` bytes.
fn within([width, height]: [u32; 2], bits: usize, limit: usize) -> (u32, u32) {
    let mut scale = 1.0;
    loop {
        let [columns, lines] =
            [width, height].map(|pixels| ((f64::from(pixels) * scale) as u32).max(1));
        let bytes = (columns as usize * bits).div_ceil(32) * 4 * lines as usize;
        if bytes <= limit {
            return (columns, lines);
        }
        scale *= (limit as f64 / bytes as f64).sqrt().min(0.9999);
    }
}

/// A PNG of the document's first page, drawn by LibreOffice. It runs with a
/// profile of its own, so a LibreOffice the user has open does not take the
/// job.
#[cfg(not(target_arch = "wasm32"))]
fn render_first_page(path: &Path) -> Result<Vec<u8>, String> {
    let program =
        super::office::soffice().ok_or_else(|| crate::tr!("ole-props", "needs-office"))?;
    let work = super::office::create_render_dir("ocs-ole-render")?;
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    super::office::convert_to(program, &path, "png", &work)
}

/// Non-interactive embed used by the control API: add the entity to `doc` and
/// return its handle. The undo snapshot is the caller's responsibility.
pub fn add_embedded_image(
    doc: &mut document::Document,
    image: &EmbeddedImage,
    origin: Vector3,
    width: f64,
) -> Result<document::Handle, String> {
    let (upper_left, lower_right) = corners_from_placement(origin, width, image.aspect());
    let ole = build_embedded_ole(image, upper_left, lower_right);
    doc.add_entity(document::EntityType::Ole2Frame(Box::new(ole)))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG 2000 file is not a portable embedded format: it is decoded and
    /// re-encoded as PNG.
    #[test]
    fn jpeg2000_is_embedded_as_png() {
        // 8x6 lossless RGB JP2.
        #[rustfmt::skip]
        const JP2: &[u8] = &[
        0x00, 0x00, 0x00, 0x0c, 0x6a, 0x50, 0x20, 0x20, 0x0d, 0x0a, 0x87, 0x0a,
        0x00, 0x00, 0x00, 0x14, 0x66, 0x74, 0x79, 0x70, 0x6a, 0x70, 0x32, 0x20,
        0x00, 0x00, 0x00, 0x00, 0x6a, 0x70, 0x32, 0x20, 0x00, 0x00, 0x00, 0x2d,
        0x6a, 0x70, 0x32, 0x68, 0x00, 0x00, 0x00, 0x16, 0x69, 0x68, 0x64, 0x72,
        0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x08, 0x00, 0x03, 0x07, 0x07,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x63, 0x6f, 0x6c, 0x72, 0x01, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0xc2, 0x6a, 0x70, 0x32,
        0x63, 0xff, 0x4f, 0xff, 0x51, 0x00, 0x2f, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x08, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x07, 0x01, 0x01, 0x07, 0x01,
        0x01, 0x07, 0x01, 0x01, 0xff, 0x52, 0x00, 0x0c, 0x00, 0x00, 0x00, 0x01,
        0x00, 0x00, 0x04, 0x04, 0x00, 0x01, 0xff, 0x5c, 0x00, 0x04, 0x40, 0x40,
        0xff, 0x64, 0x00, 0x25, 0x00, 0x01, 0x43, 0x72, 0x65, 0x61, 0x74, 0x65,
        0x64, 0x20, 0x62, 0x79, 0x20, 0x4f, 0x70, 0x65, 0x6e, 0x4a, 0x50, 0x45,
        0x47, 0x20, 0x76, 0x65, 0x72, 0x73, 0x69, 0x6f, 0x6e, 0x20, 0x32, 0x2e,
        0x35, 0x2e, 0x34, 0xff, 0x90, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x4a, 0x00, 0x01, 0xff, 0x93, 0xcf, 0xb4, 0x44, 0x14, 0x00, 0x5c, 0x88,
        0x86, 0xab, 0x00, 0x00, 0x06, 0x12, 0x0c, 0x09, 0xce, 0x12, 0x12, 0xff,
        0x7f, 0xcf, 0xb4, 0x34, 0x11, 0x50, 0x54, 0x87, 0x3b, 0xb1, 0x20, 0x00,
        0x06, 0x12, 0x12, 0xff, 0x7f, 0xcf, 0xb4, 0x54, 0x11, 0x50, 0x54, 0xad,
        0x8e, 0x33, 0x20, 0x00, 0x06, 0x12, 0x0c, 0x09, 0xce, 0x12, 0x12, 0xd6,
        0x7d, 0x80, 0x06, 0x12, 0x0f, 0xff, 0xd9,
        ];
        let embedded = EmbeddedImage::from_bytes("site.jp2".into(), JP2.to_vec()).unwrap();
        assert!(embedded.bytes.starts_with(b"\x89PNG"));
        assert_eq!((embedded.pixel_width, embedded.pixel_height), (8, 6));
    }

    /// Minimal valid PNG: a solid-colour 4×3 image through the `image` crate.
    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn a_docx_without_a_page_preview_keeps_its_original_bytes_in_dwg() {
        let dir = tempfile::tempdir().unwrap();
        let docx = dir.path().join("Antet & Co v2.DOCX");
        let bytes = b"test DOCX payload";
        std::fs::write(&docx, bytes).unwrap();
        let image =
            EmbeddedImage::from_document_with_preview(&docx, |_| Err("no converter".into()))
                .unwrap();
        assert_eq!((image.pixel_width, image.pixel_height), (520, 104));

        let mut doc = document::Document::new();
        let handle =
            add_embedded_image(&mut doc, &image, Vector3::new(0.0, 0.0, 0.0), 52.0).unwrap();
        let path = dir.path().join("embedded.dwg");
        document::DwgWriter::write_to_file(&path, &doc).unwrap();
        let reopened = document::DwgReader::from_file(&path)
            .unwrap()
            .read()
            .unwrap();
        let Some(document::EntityType::Ole2Frame(ole)) = reopened.get_entity(handle) else {
            panic!("expected the embedded DOCX");
        };
        assert_eq!(packaged_file(ole).unwrap().bytes, bytes);
        assert!(document::entities::extract_presentation(&ole.encoded_payload()).is_some());
    }

    #[test]
    fn from_bytes_keeps_png_and_measures_pixels() {
        let embedded = EmbeddedImage::from_bytes("t.png".into(), png_bytes(4, 3)).unwrap();
        assert_eq!(embedded.pixel_width, 4);
        assert_eq!(embedded.pixel_height, 3);
        assert_eq!(embedded.bytes, png_bytes(4, 3));
    }

    #[test]
    fn from_bytes_reencodes_foreign_formats_as_png() {
        // TIFF starts with II*/MM* and is not in the portable set, so it must
        // come back re-encoded as PNG.
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        let mut tiff = std::io::Cursor::new(Vec::new());
        img.write_to(&mut tiff, image::ImageFormat::Tiff).unwrap();
        let embedded = EmbeddedImage::from_bytes("t.tif".into(), tiff.into_inner()).unwrap();
        assert!(embedded.bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn packed_payload_roundtrips_through_the_extractor() {
        let png = png_bytes(4, 3);
        let image = EmbeddedImage {
            bytes: png.clone(),
            pixel_width: 4,
            pixel_height: 3,
            name: "t.png".into(),
            source: None,
        };
        let ole = build_embedded_ole(
            &image,
            Vector3::new(0.0, 3.0, 0.0),
            Vector3::new(4.0, 0.0, 0.0),
        );
        let payload = ole.encoded_payload();
        match document::entities::extract_presentation(&payload) {
            Some(document::entities::OlePresentation::Raster(bytes)) => assert_eq!(bytes, png),
            other => panic!("expected the embedded raster back, got {other:?}"),
        }
    }

    /// Other programs draw an embedded object from what its class stores, and
    /// an empty frame without that (#4641): a picture carries a metafile that
    /// draws it, besides the raster this program reads back.
    #[test]
    fn an_embedded_picture_carries_a_metafile_other_programs_draw() {
        let image = EmbeddedImage {
            bytes: png_bytes(4, 3),
            pixel_width: 4,
            pixel_height: 3,
            name: "t.png".into(),
            source: None,
        };
        let ole = build_embedded_ole(
            &image,
            Vector3::new(0.0, 3.0, 0.0),
            Vector3::new(4.0, 0.0, 0.0),
        );
        // A picture of the system's own class, plotted in colour.
        let root = &ole.storage.compound_file.as_ref().unwrap().root;
        assert_eq!(root.class_id, CLSID_STATIC_METAFILE);
        assert_eq!(ole.ole_object_type, OleObjectType::Static);
        assert_eq!(ole.lock_aspect, PLOT_HIGH_GRAPHICS);

        let contents = find_stream(root, CONTENTS).expect("the metafile").content.encode();
        let word = |at: usize| u32::from_le_bytes(contents[at..at + 4].try_into().unwrap());
        assert_eq!(word(0), 88);
        assert_eq!(contents[4..92], contents[92..180], "the header twice");
        let emf = 92;
        assert_eq!([word(emf + 40), word(emf + 48)], [0x464D_4520, (contents.len() - emf) as u32]);
        assert_eq!([word(emf + 32), word(emf + 36)], [105, 79], "4 x 3 pixels at 96 per inch");
        let mut records = Vec::new();
        let mut at = emf;
        while at < contents.len() {
            records.push(word(at));
            if word(at) == 81 {
                assert_eq!([word(at + 40), word(at + 44)], [4, 3], "the pixels to read");
                assert_eq!([word(at + 72), word(at + 76)], [4, 3], "the pixels to fill");
                let (bits, pixels) = read_dib(&contents[at + 80..at + word(at + 4) as usize]);
                assert_eq!((bits, pixels), (1, vec![[10, 20, 30]; 12]));
            }
            at += word(at + 4) as usize;
        }
        // Header, HALFTONE, its brush origin, the picture, the end.
        assert_eq!((records, at), (vec![1, 21, 13, 81, 14], contents.len()));
        assert_eq!(word(emf + 52), 5);
        assert_eq!(word(emf + 88 + 8), 4, "HALFTONE");
    }

    #[test]
    fn a_picture_over_the_limit_carries_a_coarser_copy() {
        for (size, bits) in [([4000, 3000], 24), ([1, 9_000_000], 8), ([30_000, 30_000], 8)] {
            let (columns, lines) = within(size, bits, METAFILE_LIMIT);
            let rows = |[columns, lines]: [u32; 2]| {
                (columns as usize * bits).div_ceil(32) * 4 * lines as usize
            };
            assert!(rows([columns, lines]) <= METAFILE_LIMIT, "{size:?}");
            assert!(rows([columns, lines]) > METAFILE_LIMIT * 99 / 100, "{size:?}");
            if size[0] > 1 {
                let shape = f64::from(columns) / f64::from(lines);
                assert!((shape / (f64::from(size[0]) / f64::from(size[1])) - 1.0).abs() < 1e-3);
            }
        }
        assert_eq!(within([400, 300], 24, METAFILE_LIMIT), (400, 300));

        // Black and grey stripes one pixel wide, averaged.
        let picture = image::GrayImage::from_fn(700, 300, |x, y| {
            image::Luma([if y < 20 { (x % 256) as u8 } else { (x % 2 * 200) as u8 }])
        });
        let mut bmp = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
        let image = EmbeddedImage {
            bytes: bmp.into_inner(),
            pixel_width: 700,
            pixel_height: 300,
            name: "big.bmp".into(),
            source: None,
        };
        assert!(!metafile_contents(&image, 210_000).1, "a byte per pixel");
        let (contents, coarser) = metafile_contents(&image, 100_000);
        assert!(coarser);
        assert!(contents.len() < 102_000 && contents.len() > 98_000);
        let record = 180 + 12 + 16;
        let word = |at: usize| u32::from_le_bytes(contents[at..at + 4].try_into().unwrap());
        assert_eq!(word(record), 81);
        let read = [word(record + 40), word(record + 44)];
        assert_eq!((read[0], read[1]), within([700, 300], 8, 100_000));
        assert_eq!([word(record + 72), word(record + 76)], [700, 300], "at its full size");
        let end = record + word(record + 4) as usize;
        let (bits, pixels) = read_dib(&contents[record + 80..end]);
        assert_eq!(bits, 8);
        let middle = &pixels[(read[1] / 2 * read[0]) as usize..][..read[0] as usize];
        let mean = middle.iter().map(|pixel| f64::from(pixel[0])).sum::<f64>() / f64::from(read[0]);
        assert!((mean - 100.0).abs() < 2.0, "{mean}");
        assert!(middle.iter().all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]));
    }

    /// Reads a DIB back: the bits per pixel and the pixels, top row first.
    fn read_dib(dib: &[u8]) -> (usize, Vec<[u8; 3]>) {
        let i32_at = |at: usize| i32::from_le_bytes(dib[at..at + 4].try_into().unwrap()) as usize;
        let (width, height, count) = (i32_at(4), i32_at(8), i32_at(32));
        let bits = usize::from(dib[14]);
        let pixels = &dib[40 + 4 * count..];
        let stride = (width * bits).div_ceil(32) * 4;
        assert_eq!(pixels.len(), stride * height);
        let mut out = Vec::new();
        for y in (0..height).rev() {
            let line = &pixels[y * stride..][..stride];
            for x in 0..width {
                let bgr = if bits == 24 {
                    &line[x * 3..]
                } else {
                    let k = line[x * bits / 8] >> (8 - bits - x * bits % 8);
                    &dib[40 + 4 * (usize::from(k) & ((1 << bits) - 1))..]
                };
                out.push([bgr[2], bgr[1], bgr[0]]);
            }
        }
        (bits, out)
    }

    #[test]
    fn a_presentation_uses_no_more_bits_than_its_colours_need() {
        for (colours, bits) in [(2u32, 1), (5, 4), (16, 4), (17, 8), (256, 8), (257, 24)] {
            let picture = image::RgbImage::from_fn(37, 11, |x, y| {
                let k = (y * 37 + x) % colours;
                image::Rgb([(k % 256) as u8, (k / 256 * 90) as u8, (255 - k % 256) as u8])
            });
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let image = EmbeddedImage::from_bytes("c.png".into(), png.into_inner()).unwrap();
            let presentation = presentation_dib(&image);
            assert_eq!(presentation[4], 8, "CF_DIB");
            let (depth, pixels) = read_dib(&presentation[40..]);
            assert_eq!(depth, bits, "{colours} colours");
            let expected: Vec<[u8; 3]> = picture.pixels().map(|pixel| pixel.0).collect();
            assert!(pixels == expected, "{colours} colours");
        }
    }

    #[test]
    fn see_through_pixels_are_white_in_the_presentation() {
        let picture = image::RgbaImage::from_fn(3, 1, |x, _| {
            image::Rgba([0, 0, 0, [0, 255, 128][x as usize]])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let image = EmbeddedImage::from_bytes("a.png".into(), png.into_inner()).unwrap();
        let (_, pixels) = read_dib(&presentation_dib(&image)[40..]);
        assert_eq!(pixels, [[255; 3], [0; 3], [127; 3]]);
    }

    #[test]
    fn dwg_roundtrip_preserves_the_embedded_picture() {
        let png = png_bytes(4, 3);
        let image = EmbeddedImage {
            bytes: png.clone(),
            pixel_width: 4,
            pixel_height: 3,
            name: "t.png".into(),
            source: None,
        };
        let mut doc = document::Document::new();
        let handle =
            add_embedded_image(&mut doc, &image, Vector3::new(10.0, 10.0, 0.0), 20.0).unwrap();

        let dir = std::env::temp_dir().join("ocs_ole_embed_tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("embedded_roundtrip.dwg");
        document::DwgWriter::write_to_file(&path, &doc).unwrap();

        let mut reader = document::DwgReader::from_file(&path).unwrap();
        let reopened = reader.read().unwrap();
        std::fs::remove_file(&path).ok();

        let ole = match reopened.get_entity(handle) {
            Some(document::EntityType::Ole2Frame(ole)) => ole,
            other => panic!("expected the Ole2Frame back, got {other:?}"),
        };
        // Corners survive: 20 wide at aspect 4:3 → 15 tall, base at (10,10).
        assert_eq!(ole.lower_right_corner, Vector3::new(30.0, 10.0, 0.0));
        assert_eq!(ole.upper_left_corner, Vector3::new(10.0, 25.0, 0.0));
        match document::entities::extract_presentation(&ole.encoded_payload()) {
            Some(document::entities::OlePresentation::Raster(bytes)) => assert_eq!(bytes, png),
            other => panic!("expected the embedded raster back, got {other:?}"),
        }
    }

    /// Opening a drawing and saving it leaves its pictures as they are: one
    /// of today, and those of earlier versions, which stored the file alone
    /// and later a bitmap beside it. Each shows the file's own pixels.
    #[test]
    fn a_drawing_saved_again_keeps_the_bytes_of_its_pictures() {
        use document::entities::{extract_presentation, OlePresentation};
        let image = EmbeddedImage::from_bytes("a.png".into(), png_bytes(4, 3)).unwrap();
        let now =
            build_embedded_ole(&image, Vector3::new(0.0, 3.0, 0.0), Vector3::new(4.0, 0.0, 0.0));
        let earlier = |with_bitmap: bool| {
            let mut ole = now.clone();
            ole.lock_aspect = 0;
            let root = &mut ole.storage.compound_file.as_mut().unwrap().root;
            root.class_id = [0; 16];
            root.entries.retain(|entry| match entry {
                CompoundEntry::Stream(stream) => stream.name == OLE10NATIVE,
                _ => false,
            });
            assert_eq!(root.entries.len(), 1);
            if with_bitmap {
                let mut bitmap = root.entries[0].clone();
                if let CompoundEntry::Stream(stream) = &mut bitmap {
                    stream.name = OLE_PRES.into();
                    let data = BinaryRecord::split(&presentation_dib(&image), 4096);
                    stream.content = CompoundStreamContent::Binary(data);
                }
                root.entries.push(bitmap);
            }
            ole
        };
        for ole in [earlier(false), earlier(true), now.clone()] {
            let stored = ole.encoded_payload();
            match extract_presentation(&stored) {
                Some(OlePresentation::Raster(shown)) => assert_eq!(shown, image.bytes),
                other => panic!("the picture shows {other:?}"),
            }
            for extension in ["dwg", "dxf"] {
                let mut drawing = document::Document::new();
                let frame = document::EntityType::Ole2Frame(Box::new(ole.clone()));
                let handle = drawing.add_entity(frame).unwrap();
                for _ in 0..3 {
                    let version = drawing.version;
                    let file = crate::io::save_to_bytes(&drawing, extension, version).unwrap();
                    drawing = crate::io::load_bytes(&format!("a.{extension}"), file).unwrap();
                    let Some(document::EntityType::Ole2Frame(read)) = drawing.get_entity(handle)
                    else {
                        panic!("the picture is gone from the {extension}");
                    };
                    assert!(read.encoded_payload() == stored, "{extension}");
                    assert_eq!(read.lock_aspect, ole.lock_aspect);
                }
            }
        }
    }

    #[test]
    fn packaged_file_rejects_overflow_lengths() {
        let mut body = vec![2, 0];
        body.extend_from_slice(b"a\0b\0");
        body.extend_from_slice(&[0, 0, 3, 0]);
        body.extend_from_slice(&u32::MAX.to_le_bytes());
        body.extend_from_slice(&[0u8; 8]);
        let mut native = (body.len() as u32).to_le_bytes().to_vec();
        native.extend(body);
        let mut ole = Ole2Frame::new();
        ole.storage.compound_file = Some(CompoundFile {
            minor_version: 0x003E,
            major_version: 3,
            transaction_signature: 0,
            root: CompoundStorage {
                name: "Root Entry".to_string(),
                class_id: CLSID_PACKAGE,
                state_bits: 0,
                creation_time: 0,
                modified_time: 0,
                entries: vec![CompoundEntry::Stream(CompoundStream {
                    name: OLE10NATIVE.to_string(),
                    class_id: [0; 16],
                    state_bits: 0,
                    creation_time: 0,
                    modified_time: 0,
                    content: CompoundStreamContent::Binary(BinaryRecord::split(&native, 4096)),
                })],
            },
        });
        assert!(packaged_file(&ole).is_none());
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut cursor = std::io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        cursor.into_inner()
    }

    fn ole_with_stream(name: &str, data: &[u8]) -> Ole2Frame {
        let upper_left = Vector3::new(0.0, 10.0, 0.0);
        let lower_right = Vector3::new(10.0, 0.0, 0.0);
        let mut ole = Ole2Frame::new();
        ole.ole_object_type = OleObjectType::Embedded;
        ole.upper_left_corner = upper_left;
        ole.lower_right_corner = lower_right;
        ole.envelope = OleFrameEnvelope::Geometry {
            marker: GEOMETRY_MARKER,
            upper_right: Vector3::new(lower_right.x, upper_left.y, upper_left.z),
            lower_left: Vector3::new(upper_left.x, lower_right.y, lower_right.z),
            extension_records: BinaryRecord::split(&EMBEDDED_HEADER, 4096),
        };
        ole.storage.compound_file = Some(CompoundFile {
            minor_version: 0x003E,
            major_version: 3,
            transaction_signature: 0,
            root: CompoundStorage {
                name: "Root Entry".to_string(),
                class_id: [0; 16],
                state_bits: 0,
                creation_time: 0,
                modified_time: 0,
                entries: vec![CompoundEntry::Stream(CompoundStream {
                    name: name.to_string(),
                    class_id: [0; 16],
                    state_bits: 0,
                    creation_time: 0,
                    modified_time: 0,
                    content: CompoundStreamContent::Binary(BinaryRecord::split(data, 4096)),
                })],
            },
        });
        ole
    }

    #[test]
    fn extract_ole_file_reads_ooxml_xlsx_and_docx_from_package_stream() {
        let xlsx = zip_of(&[("xl/workbook.xml", b"<workbook/>")]);
        let ole_xlsx = ole_with_stream("Package", &xlsx);
        let got = extract_ole_file(&ole_xlsx).unwrap();
        assert_eq!(got.kind, EmbeddedFileKind::Spreadsheet);
        assert_eq!(got.file.name, "ole_workbook.xlsx");
        assert_eq!(got.file.bytes, xlsx);

        let docx = zip_of(&[("word/document.xml", b"<w:document/>")]);
        let ole_docx = ole_with_stream("Package", &docx);
        let got = extract_ole_file(&ole_docx).unwrap();
        assert_eq!(got.kind, EmbeddedFileKind::Document);
        assert_eq!(got.file.name, "ole_document.docx");
        assert_eq!(got.file.bytes, docx);
    }

    #[test]
    fn extract_ole_file_reads_biff8_workbook_and_word_document_across_dwg_roundtrip() {
        let mut doc = document::Document::new();
        let xls_ole = ole_with_stream("Workbook", b"biff8-workbook-bytes");
        let h_xls = doc
            .add_entity(document::EntityType::Ole2Frame(Box::new(xls_ole)))
            .unwrap();
        let doc_ole = ole_with_stream("WordDocument", b"classic-word-bytes");
        let h_doc = doc
            .add_entity(document::EntityType::Ole2Frame(Box::new(doc_ole)))
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy_ole.dwg");
        document::DwgWriter::write_to_file(&path, &doc).unwrap();
        let reopened = document::DwgReader::from_file(&path)
            .unwrap()
            .read()
            .unwrap();

        let Some(document::EntityType::Ole2Frame(re_xls)) = reopened.get_entity(h_xls) else {
            panic!("expected XLS Ole2Frame");
        };
        let got_xls = extract_ole_file(re_xls).unwrap();
        assert_eq!(got_xls.kind, EmbeddedFileKind::Spreadsheet);
        assert_eq!(got_xls.file.name, "ole_workbook.xls");
        assert!(got_xls.file.bytes.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"));

        let Some(document::EntityType::Ole2Frame(re_doc)) = reopened.get_entity(h_doc) else {
            panic!("expected DOC Ole2Frame");
        };
        let got_doc = extract_ole_file(re_doc).unwrap();
        assert_eq!(got_doc.kind, EmbeddedFileKind::Document);
        assert_eq!(got_doc.file.name, "ole_document.doc");
        assert!(got_doc.file.bytes.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"));
    }

    #[test]
    fn extract_ole_file_classifies_packaged_files_and_skips_plain_rasters() {
        let pkg = build_embedded_ole(
            &EmbeddedImage {
                bytes: png_bytes(2, 2),
                pixel_width: 2,
                pixel_height: 2,
                name: "sheet.xlsx".into(),
                source: Some(PackagedFile {
                    name: "budget.xlsx".into(),
                    bytes: b"xlsx-bytes".to_vec(),
                }),
            },
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
        );
        let got = extract_ole_file(&pkg).unwrap();
        assert_eq!(got.kind, EmbeddedFileKind::Spreadsheet);
        assert_eq!(got.file.name, "budget.xlsx");
        assert_eq!(got.file.bytes, b"xlsx-bytes");

        let raster_only = build_embedded_ole(
            &EmbeddedImage {
                bytes: png_bytes(2, 2),
                pixel_width: 2,
                pixel_height: 2,
                name: "pic.png".into(),
                source: None,
            },
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
        );
        assert!(extract_ole_file(&raster_only).is_none());
        assert!(!has_extractable_ole_file(&raster_only));
    }

    #[test]
    fn has_extractable_ole_file_matches_extract_ole_file_across_variants() {
        // Multi-chunk (> 8 KiB) OOXML Package spanning 3+ BinaryRecord chunks.
        let large_sheet = vec![b' '; 9000];
        let large_xlsx = zip_of(&[
            ("xl/workbook.xml", b"<workbook/>"),
            ("xl/worksheets/sheet1.xml", &large_sheet),
        ]);
        let ole_large_xlsx = ole_with_stream("Package", &large_xlsx);
        assert!(has_extractable_ole_file(&ole_large_xlsx));
        assert!(extract_ole_file(&ole_large_xlsx).is_some());

        // Large multi-chunk Ole10Native packaged file.
        let large_pkg = build_embedded_ole(
            &EmbeddedImage {
                bytes: png_bytes(2, 2),
                pixel_width: 2,
                pixel_height: 2,
                name: "large.docx".into(),
                source: Some(PackagedFile {
                    name: "large.docx".into(),
                    bytes: vec![0x41; 9000],
                }),
            },
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
        );
        assert!(has_extractable_ole_file(&large_pkg));
        assert!(extract_ole_file(&large_pkg).is_some());

        // ODF spreadsheet (mimetype entry).
        let ods = zip_of(&[(
            "mimetype",
            b"application/vnd.oasis.opendocument.spreadsheet",
        )]);
        let ole_ods = ole_with_stream("Package", &ods);
        assert!(has_extractable_ole_file(&ole_ods));
        assert_eq!(
            extract_ole_file(&ole_ods).unwrap().file.name,
            "ole_workbook.ods"
        );

        // Hint-only Package (non-ZIP body, source_application hint).
        let mut ole_hint = ole_with_stream("Package", b"not-a-zip");
        ole_hint.source_application = "Microsoft Excel".to_string();
        assert!(has_extractable_ole_file(&ole_hint));
        assert!(extract_ole_file(&ole_hint).is_some());

        // Unknown non-Office Package must return false even if BIFF8 streams exist.
        let ole_unknown_pkg = ole_with_stream("Package", b"not-a-zip");
        assert!(!has_extractable_ole_file(&ole_unknown_pkg));
        assert!(extract_ole_file(&ole_unknown_pkg).is_none());

        // Classic BIFF8 streams.
        for stream_name in ["Workbook", "Book", "WordDocument", "PowerPoint Document"] {
            let ole_biff = ole_with_stream(stream_name, b"legacy-stream");
            assert!(has_extractable_ole_file(&ole_biff), "{stream_name}");
            assert!(extract_ole_file(&ole_biff).is_some(), "{stream_name}");
        }

        // Empty / placeholder Ole2Frame.
        let empty = build_placeholder_ole(Vector3::new(0.0, 1.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        assert!(!has_extractable_ole_file(&empty));
        assert!(extract_ole_file(&empty).is_none());

        // Overflow Ole10Native length.
        let mut body = vec![2, 0];
        body.extend_from_slice(b"a\0b\0");
        body.extend_from_slice(&[0, 0, 3, 0]);
        body.extend_from_slice(&u32::MAX.to_le_bytes());
        body.extend_from_slice(&[0u8; 8]);
        let mut native = (body.len() as u32).to_le_bytes().to_vec();
        native.extend(body);
        let overflow_ole = ole_with_stream(OLE10NATIVE, &native);
        assert!(!has_extractable_ole_file(&overflow_ole));
        assert!(extract_ole_file(&overflow_ole).is_none());
    }

    #[test]
    fn spreadsheets_without_a_page_preview_keep_their_original_bytes_in_dwg() {
        let dir = tempfile::tempdir().unwrap();
        for (file_name, payload) in [
            ("schedule.xlsx", b"test XLSX payload".as_slice()),
            ("budget.ods", b"test ODS payload".as_slice()),
        ] {
            let path = dir.path().join(file_name);
            std::fs::write(&path, payload).unwrap();
            let image =
                EmbeddedImage::from_document_with_preview(&path, |_| Err("no converter".into()))
                    .unwrap();
            assert_eq!((image.pixel_width, image.pixel_height), (520, 104));

            let mut doc = document::Document::new();
            let handle =
                add_embedded_image(&mut doc, &image, Vector3::new(0.0, 0.0, 0.0), 52.0).unwrap();
            let dwg_path = dir.path().join(format!("{file_name}.dwg"));
            document::DwgWriter::write_to_file(&dwg_path, &doc).unwrap();
            let reopened = document::DwgReader::from_file(&dwg_path)
                .unwrap()
                .read()
                .unwrap();
            let Some(document::EntityType::Ole2Frame(ole)) = reopened.get_entity(handle) else {
                panic!("expected the embedded {file_name}");
            };
            assert!(has_extractable_ole_file(ole));
            let extracted = extract_ole_file(ole).unwrap();
            assert_eq!(extracted.kind, EmbeddedFileKind::Spreadsheet);
            assert_eq!(extracted.file.bytes, payload);
        }
    }

    /// The packager writes names in the ANSI code page; the letters were
    /// lost, and the file was opened and saved under the broken name.
    #[test]
    fn a_packaged_file_keeps_the_accented_letters_of_its_name() {
        let file = PackagedFile {
            name: "Xbersicht.xlsx".into(),
            bytes: b"cells".to_vec(),
        };
        let mut native = package_native(&file);
        for byte in native.iter_mut().filter(|b| **b == b'X') {
            *byte = 0xDC;
        }
        let mut ole = build_placeholder_ole(Vector3::ZERO, Vector3::ZERO);
        ole.storage = StructuredStoragePayload {
            leading_records: Vec::new(),
            compound_file: Some(CompoundFile {
                minor_version: 0x003E,
                major_version: 3,
                transaction_signature: 0,
                root: CompoundStorage {
                    name: "Root Entry".to_string(),
                    class_id: CLSID_PACKAGE,
                    state_bits: 0,
                    creation_time: 0,
                    modified_time: 0,
                    entries: vec![CompoundEntry::Stream(CompoundStream {
                        name: OLE10NATIVE.to_string(),
                        class_id: [0; 16],
                        state_bits: 0,
                        creation_time: 0,
                        modified_time: 0,
                        content: CompoundStreamContent::Binary(BinaryRecord::split(&native, 4096)),
                    })],
                },
            }),
            trailing_records: Vec::new(),
        };
        let packaged = packaged_file(&ole).expect("a package");
        assert_eq!(packaged.name, "Übersicht.xlsx");
        assert_eq!(packaged.bytes, b"cells");
    }
}
