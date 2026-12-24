//! Shared SAVE/serialize pipeline pieces.
//!
//! Both sides of the browser worker boundary use this crate so the DWG/DXF
//! byte serialization and the worker wire format have exactly one
//! implementation:
//!
//! - the app crate's inline `io::save_to_bytes` (native host fallback and the
//!   web fallback path when the worker is unavailable), and
//! - `ocs_web_worker`'s `serialize_document` action, which runs the same
//!   serialization on the dedicated worker thread.
//!
//! The document-crossing helpers (bincode encode/decode plus the runtime-field
//! sidecar) are also shared with the existing `parse_document` action, which
//! returns documents over the same boundary in the opposite direction.

use document::{
    push_read_diagnostic, Document, DwgWriter, DxfWriter, Format, ReadDiagnostic, ReadOutcome,
    ReadStage, ReadStats,
};

mod dwg_read_limits;
mod dxf_reference_integrity;
mod ifccad;

/// Initial choice in Save As. Existing drawings use their actual file settings.
pub const NEW_IFCCAD_STORAGE: document::ifccad::IfccadStorage = document::ifccad::IfccadStorage {
    encoding: document::ifccad::IfccadEncoding::Cbor,
    compressed: true,
};
/// Plain IFCX: JSON text, what other programs expect in an `.ifcx` file.
pub(crate) const IFCX_STORAGE: document::ifccad::IfccadStorage = document::ifccad::IfccadStorage {
    encoding: document::ifccad::IfccadEncoding::Json,
    compressed: false,
};
mod save_warning_groups;
#[cfg(test)]
mod save_warning_tests;

pub use save_warning_groups::grouped_save_warnings;

pub use dwg_read_limits::{
    dwg_decompressed_budget, dwg_decompression_budget_message, dwg_read_error_message,
    dwg_read_options, is_dwg_decompression_budget_error, DWG_DECOMPRESSED_MIN_BYTES,
    DWG_DECOMPRESSED_RATIO,
};
pub use dxf_reference_integrity::{
    dwg_holds_all, dwg_skips_entity, dwg_skips_object, has_omitted_dxf_records, prune_omitted_dxf_records,
    prune_unwritable_dwg_records, records_lost_in_dwg, records_lost_in_dxf,
};

/// Worker protocol version. Bumped whenever a request/response payload shape
/// changes; the `?v=` cache-buster on the worker URL must match. v5 adds the
/// `serialize` action and extends the runtime-field sidecar with
/// `graphic_data`.
/// v6 selects the updated Document codec for external plot styles.
/// v7 includes typed DWG FileDepList records in the serialized Document.
pub const PROTOCOL_VERSION: u16 = 7;

/// Whether a strict read that ended with `error` is worth a second, lenient one:
/// the bytes are damaged or unusual, not out of reach.
pub fn recoverable_reader_error(error: &document::DxfError) -> bool {
    matches!(
        error,
        document::DxfError::Compression(_)
            | document::DxfError::Parse(_)
            | document::DxfError::InvalidDxfCode(_)
            | document::DxfError::InvalidHandle(_)
            | document::DxfError::ObjectNotFound(_)
            | document::DxfError::InvalidEntityType(_)
            | document::DxfError::ChecksumMismatch { .. }
            | document::DxfError::InvalidHeader(_)
            | document::DxfError::InvalidFormat(_)
            | document::DxfError::InvalidSentinel(_)
            | document::DxfError::Decompression(_)
            | document::DxfError::Encoding(_)
    )
}

/// Serialize a document to an in-memory byte buffer, format chosen by `ext`
/// (`dxf` → DXF, a listed converter's extension → that converter, anything
/// else → DWG). The document is expected to be fully prepared for saving
/// (version stamped, current styles synced, dimension blocks baked) — see the
/// app crate's `io::prepare_document_for_save`, which owns that app-side half
/// of the pipeline.
pub fn serialize_document(doc: &Document, ext: &str) -> Result<Vec<u8>, String> {
    let ext = ext.to_lowercase();
    if ext == "dxf" {
        let mut pruned;
        let doc = if has_omitted_dxf_records(doc) {
            pruned = doc.clone();
            prune_omitted_dxf_records(&mut pruned);
            &pruned
        } else {
            doc
        };
        return DxfWriter::new(doc)
            .write_to_vec()
            .map_err(|e| e.to_string());
    }
    if let Some(format) = external_format(&ext) {
        return write_external(doc, format, false);
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    DwgWriter::write_to_writer(&mut buf, doc).map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

// ── Other formats ──────────────────────────────────────────────────────────

/// Converters for formats other than DWG/DXF, which keep their own richer read
/// and write paths. A converter crate implementing [`Format`] is listed here to
/// become available to open, save and the file dialogs.
const EXTERNAL_FORMATS: &[&(dyn Format + Sync)] =
    &[&ifccad::IfccadFormat, &ifccad::IfcxFormat, &ifccad::IfccadCborFormat];

pub fn external_formats() -> &'static [&'static (dyn Format + Sync)] {
    EXTERNAL_FORMATS
}

/// The listed converter with this name, in any case.
pub fn external_format_by_name(name: &str) -> Option<&'static (dyn Format + Sync)> {
    external_formats().iter().copied().find(|format| format.name().eq_ignore_ascii_case(name))
}

/// The listed converter for files with extension `ext`, if any.
pub fn external_format(ext: &str) -> Option<&'static (dyn Format + Sync)> {
    EXTERNAL_FORMATS.iter().copied().find(|format| {
        format
            .extensions()
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
    })
}

pub fn is_ifccad_extension(ext: &str) -> bool {
    [&ifccad::IfccadFormat as &dyn Format, &ifccad::IfcxFormat, &ifccad::IfccadCborFormat]
        .into_iter()
        .flat_map(|format| format.extensions())
        .any(|candidate| candidate.eq_ignore_ascii_case(ext))
}

/// The extensions of the drawings that can be read, and `also` these: what every
/// file dialog that asks for a drawing lists. Some desktops tell case apart.
pub fn drawing_extensions(also: &[&'static str]) -> Vec<String> {
    let converters = external_formats().iter().flat_map(|format| format.extensions());
    ["dwg", "dxf"]
        .iter()
        .chain(converters)
        .chain(also)
        .flat_map(|ext| [ext.to_string(), ext.to_uppercase()])
        .collect()
}

/// Whether `path` has the extension of a drawing that can be read.
pub fn is_drawing_path(path: &std::path::Path) -> bool {
    let extension = path.extension().and_then(|ext| ext.to_str());
    extension.is_some_and(|ext| drawing_extensions(&[]).iter().any(|known| known.eq_ignore_ascii_case(ext)))
}

/// Filename gate shared by browser drop and URL opening. Matches the reader's
/// extension convention, including dot-less names such as `DWG`.
pub fn is_drawing_name(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or_default();
    extension.eq_ignore_ascii_case("dwg")
        || extension.eq_ignore_ascii_case("dxf")
        || external_format(extension).is_some()
}

/// Write `doc` with a converter. Unless the user allowed it beforehand (see
/// [`external_losses`]), a loss refuses the save, so a drawing never drops
/// content silently; the error names what could not be carried over.
pub fn write_external(
    doc: &Document,
    format: &dyn Format,
    allow_loss: bool,
) -> Result<Vec<u8>, String> {
    write_external_for_edit(doc, format, allow_loss, None)
        .map_err(|error| format!("{}: {error}", format.name()))
}

/// Why a converter wrote nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteRefusal {
    /// The format cannot carry this content, and the user has not been asked.
    Losses(Vec<String>),
    Failed(String),
}

impl From<String> for WriteRefusal {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl std::fmt::Display for WriteRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Losses(losses) => write!(f, "cannot carry over: {}", losses.join("; ")),
            Self::Failed(error) => f.write_str(error),
        }
    }
}

pub fn write_external_for_edit(
    doc: &Document,
    format: &dyn Format,
    allow_loss: bool,
    session: Option<&IfccadSession>,
) -> Result<Vec<u8>, WriteRefusal> {
    let extension = format.extensions().first().copied().unwrap_or_default();
    if let Some(session) = session {
        session.check_destination(doc, extension)?;
    }
    let (bytes, losses) = if let Some(session) = session.filter(|_| is_ifccad_extension(extension))
    {
        let result = session.export(doc, Some(allow_loss))?;
        let storage = match extension {
            "cbor" => document::ifccad::IfccadStorage { compressed: false, ..NEW_IFCCAD_STORAGE },
            "ifcx" => IFCX_STORAGE,
            _ => session.storage().unwrap_or(IFCX_STORAGE),
        };
        let bytes = storage.encode(&result.drawing).map_err(|error| error.to_string())?;
        (bytes, result.losses)
    } else {
        let (bytes, losses) = format
            .write(doc)
            .map_err(|e| format!("{}: {e}", format.name()))?;
        if !losses.is_empty() && !allow_loss {
            return Err(WriteRefusal::Losses(save_warning_messages(&losses)));
        }
        (bytes, losses)
    };
    for message in save_warning_messages(&losses) {
        log::warn!("{} does not carry over: {message}", format.name());
    }
    Ok(bytes)
}

/// What writing `doc` with `format` would lose, so the user can be asked
/// before the save.
pub fn external_losses(doc: &Document, format: &dyn Format) -> Result<Vec<String>, String> {
    let (_, losses) = format
        .write(doc)
        .map_err(|e| format!("{}: {e}", format.name()))?;
    Ok(losses.into_iter().map(|loss| loss.message).collect())
}

pub fn external_losses_for_edit(
    doc: &Document,
    format: &dyn Format,
    session: Option<&IfccadSession>,
) -> Result<Vec<String>, String> {
    let Some(session) = session else {
        return external_save_warnings(doc, format);
    };
    let extension = format.extensions().first().copied().unwrap_or_default();
    session.check_destination(doc, extension)?;
    if !is_ifccad_extension(extension) {
        return external_save_warnings(doc, format);
    }
    let outcome = session.export(doc, None).map_err(|error| error.to_string())?;
    Ok(save_warning_messages(&outcome.losses))
}

fn save_warning_messages(losses: &[document::Loss]) -> Vec<String> {
    grouped_save_warnings(losses.iter().map(|loss| {
        (
            loss.handle.map(|handle| handle.value()),
            loss.message.as_str(),
        )
    }))
}

fn external_save_warnings(doc: &Document, format: &dyn Format) -> Result<Vec<String>, String> {
    let (_, losses) = format
        .write(doc)
        .map_err(|error| format!("{}: {error}", format.name()))?;
    Ok(save_warning_messages(&losses))
}

/// Diagnostic code for something a converter could not carry over on read.
pub const CONVERSION_LOSS: &str = "conversion-loss";

/// Read `bytes` with a converter. What it could not carry over travels as
/// read diagnostics, reported when the drawing opens; it is not damage, so the
/// read does not count as recovered.
pub fn read_external(format: &dyn Format, bytes: &[u8]) -> Result<ReadOutcome, String> {
    let (document, losses) = format.read(bytes).map_err(|error| {
        if format.extensions().contains(&"ifcx") {
            ifccad::read_error(bytes, &error.to_string())
        } else {
            format!("{}: {error}", format.name())
        }
    })?;
    Ok(external_read_outcome(document, losses))
}

fn external_read_outcome(document: Document, losses: Vec<document::Loss>) -> ReadOutcome {
    let output_entities = document.entities().count();
    let output_objects = document.objects.len();
    // The open path refuses a read that decoded no records; an empty
    // drawing from a converter is still a complete read.
    let records = (output_entities + output_objects).max(1);
    let mut stats = ReadStats {
        record_stream_read: true,
        stream_completed: true,
        source_records: records,
        decoded_source_records: records,
        output_entities,
        output_objects,
        ..Default::default()
    };
    for loss in losses {
        let mut diagnostic =
            ReadDiagnostic::new(CONVERSION_LOSS, ReadStage::RecordStream, loss.message);
        diagnostic.record_handle = loss.handle.map(|handle| handle.value());
        push_read_diagnostic(&mut stats.diagnostics, diagnostic);
    }
    ReadOutcome::new(document, stats)
}

pub use ifccad::{check_cad_references, read_ifccad_for_edit, read_ifccad_source, ExternalSourceBytes, IfccadSession};

// ── Runtime-field sidecar ──────────────────────────────────────────────────

/// Per-entity fields the codec marks `serde(skip)` on `EntityCommon` (raw
/// DWG storage/round-trip data the logical model does not own). They do not
/// survive a bincode crossing on their own, so every document that crosses
/// the worker boundary carries them beside the payload and re-installs them
/// after decode — otherwise the saved file would silently lose per-entity
/// linetype/material/plotstyle handles and raw graphic bytes.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EntityRuntimeFields {
    pub handle: u64,
    pub linetype_handle: Option<u64>,
    pub color_book_handle: Option<u64>,
    pub face_visual_style_handle: Option<u64>,
    pub edge_visual_style_handle: Option<u64>,
    pub material_flags: u8,
    pub material_handle: Option<u64>,
    pub shadow_flags: u8,
    pub plotstyle_flags: u8,
    pub plotstyle_handle: Option<u64>,
    pub entity_mode: Option<u8>,
    pub has_ds_data: bool,
    pub graphic_data: Option<Vec<u8>>,
}

/// Collect the serde-skipped runtime fields of every entity in `doc`.
pub fn extract_entity_runtime_fields(doc: &Document) -> Vec<EntityRuntimeFields> {
    doc.entities()
        .map(|entity| {
            let common = entity.common();
            let handle = |value: Option<document::Handle>| value.map(|handle| handle.value());
            EntityRuntimeFields {
                handle: common.handle.value(),
                linetype_handle: handle(common.linetype_handle),
                color_book_handle: handle(common.color_book_handle),
                face_visual_style_handle: handle(common.face_visual_style_handle),
                edge_visual_style_handle: handle(common.edge_visual_style_handle),
                material_flags: common.material_flags,
                material_handle: handle(common.material_handle),
                shadow_flags: common.shadow_flags,
                plotstyle_flags: common.plotstyle_flags,
                plotstyle_handle: handle(common.plotstyle_handle),
                entity_mode: common.entity_mode,
                has_ds_data: common.has_ds_data,
                graphic_data: common.graphic_data.clone(),
            }
        })
        .collect()
}

/// Re-install runtime fields collected by [`extract_entity_runtime_fields`]
/// into a document that crossed a serde boundary. Entities whose handle no
/// longer resolves are skipped silently (mirrors the parse direction).
pub fn restore_entity_runtime_fields(document: &mut Document, fields: Vec<EntityRuntimeFields>) {
    let handle = |value: Option<u64>| value.map(document::Handle::new);
    for fields in fields {
        let Some(entity) = document.get_entity_mut(document::Handle::new(fields.handle)) else {
            continue;
        };
        let common = entity.common_mut();
        common.linetype_handle = handle(fields.linetype_handle);
        common.color_book_handle = handle(fields.color_book_handle);
        common.face_visual_style_handle = handle(fields.face_visual_style_handle);
        common.edge_visual_style_handle = handle(fields.edge_visual_style_handle);
        common.material_flags = fields.material_flags;
        common.material_handle = handle(fields.material_handle);
        common.shadow_flags = fields.shadow_flags;
        common.plotstyle_flags = fields.plotstyle_flags;
        common.plotstyle_handle = handle(fields.plotstyle_handle);
        common.entity_mode = fields.entity_mode;
        common.has_ds_data = fields.has_ds_data;
        common.graphic_data = fields.graphic_data;
    }
}

// ── Worker wire format (`serialize` action) ────────────────────────────────
//
// Request  (main → worker): bincode `(PROTOCOL_VERSION, ext, &Document,
//           Vec<EntityRuntimeFields>)` transferred as an ArrayBuffer.
// Response (worker → main): bincode `(PROTOCOL_VERSION, Result<Vec<u8>,
//           String>)` — the encoded DWG/DXF bytes on success, the writer's
//           error text on failure.

/// Encode a prepared document for the trip main → worker. Costs one bincode
/// pass over the document plus the runtime-field sidecar; see the crate docs
/// for why the sidecar exists.
pub fn encode_request(doc: &Document, ext: &str) -> Result<Vec<u8>, String> {
    let runtime_fields = extract_entity_runtime_fields(doc);
    bincode::serialize(&(PROTOCOL_VERSION, ext, doc, runtime_fields))
        .map_err(|error| format!("encode save document for worker: {error}"))
}

/// Decode a `serialize` request on the worker: returns the document (with
/// runtime fields restored) and the target extension.
pub fn decode_request(bytes: &[u8]) -> Result<(Document, String), String> {
    use bincode::Options as _;
    let (version, ext, mut document, runtime_fields): (
        u16,
        String,
        Document,
        Vec<EntityRuntimeFields>,
    ) = bincode::options()
        .with_fixint_encoding()
        .allow_trailing_bytes()
        .with_limit(bytes.len() as u64)
        .deserialize(bytes)
        .map_err(|error| format!("decode save document: {error}"))?;
    if version != PROTOCOL_VERSION {
        return Err(format!(
            "serializer worker protocol mismatch: expected {PROTOCOL_VERSION}, received {version}"
        ));
    }
    restore_entity_runtime_fields(&mut document, runtime_fields);
    Ok((document, ext))
}

/// Encode the worker's reply: the serialized drawing bytes, or the error text.
pub fn encode_response(result: Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    bincode::serialize(&(PROTOCOL_VERSION, result))
        .map_err(|error| format!("encode save response: {error}"))
}

/// Decode the worker's reply on the main thread, rejecting stale-protocol
/// payloads.
pub fn decode_response(bytes: &[u8]) -> Result<Result<Vec<u8>, String>, String> {
    use bincode::Options as _;
    let (version, result): (u16, Result<Vec<u8>, String>) = bincode::options()
        .with_fixint_encoding()
        .allow_trailing_bytes()
        .with_limit(bytes.len() as u64)
        .deserialize(bytes)
        .map_err(|error| format!("decode save response: {error}"))?;
    if version != PROTOCOL_VERSION {
        return Err(format!(
            "serializer worker protocol mismatch: expected {PROTOCOL_VERSION}, received {version}"
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{EntityType, Line, Point};
    use document::types::Vector3;

    fn sample_document() -> Document {
        let mut doc = Document::new();
        let mut pt = Point::new();
        pt.common.handle = doc.allocate_handle();
        pt.common.layer = "RUNTIME-FIELDS".to_string();
        // Fill every serde-skipped field with a recognizable value.
        pt.common.linetype_handle = Some(document::Handle::new(0xABCD));
        pt.common.color_book_handle = Some(document::Handle::new(0x101));
        pt.common.material_flags = 0b11;
        pt.common.material_handle = Some(document::Handle::new(0x202));
        pt.common.plotstyle_flags = 0b11;
        pt.common.plotstyle_handle = Some(document::Handle::new(0x303));
        pt.common.shadow_flags = 7;
        pt.common.entity_mode = Some(2);
        pt.common.has_ds_data = true;
        pt.common.graphic_data = Some(vec![0xDE, 0xAD, 0xBE, 0xEF]);
        let _ = doc.add_entity(EntityType::Point(pt));
        let mut line = Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.handle = doc.allocate_handle();
        let _ = doc.add_entity(EntityType::Line(line));
        doc
    }

    #[test]
    fn ifccad_names_pass_the_shared_web_open_filter() {
        for name in [
            "plan.ifccad",
            "PLAN.IFCCAD",
            "plan.ifcx",
            "PLAN.IFCX",
            "plan.dwg",
            "PLAN.DXF",
        ] {
            assert!(is_drawing_name(name), "{name}");
        }
        for name in ["plan.ifccad.txt", "image.png", "model.ifc", ""] {
            assert!(!is_drawing_name(name), "{name}");
        }
    }

    #[test]
    fn ifccad_extension_aliases_roundtrip_through_the_production_reader() {
        // Only a line: the sample's named plot-style handle is a reported
        // IFCCAD loss, and this test is about the extension aliases.
        let mut source = Document::new();
        let mut line = Line::new();
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.handle = source.allocate_handle();
        let _ = source.add_entity(EntityType::Line(line));
        for extension in ["ifccad", "IFCCAD", "ifcx", "IFCX"] {
            let format = external_format(extension).expect("native drawing extension");
            let bytes = serialize_document(&source, extension).unwrap();
            assert_eq!(bytes.first(), Some(&b'{'), "must not fall back to DWG");
            let reopened = read_external(format, &bytes).unwrap();
            assert!(reopened
                .document
                .entities()
                .any(|e| matches!(e, EntityType::Line(_))));
            assert!(read_external(format, b"{}").is_err());
        }
        for name in ["ifccad", "ifcx"] {
            let format = external_format_by_name(name).unwrap();
            assert_eq!(format.extensions(), [name]);
        }
    }

    #[test]
    fn ifccad_read_explains_missing_drawing_without_calling_bim_invalid() {
        let bytes = br#"{"header":{"ifcxVersion":"ifcx_alpha"},"imports":[],"schemas":{},"data":[{"path":"wall","attributes":{"usd::usdgeom::mesh":{"points":[]}}}]}"#;
        let error = read_external(&document::Ifccad, bytes).unwrap_err();
        assert!(
            error.contains("does not contain an IFCCAD drawing"),
            "{error}"
        );
        assert!(error.contains("BIM"), "{error}");
        assert!(!error.contains("Invalid IFCX file"), "{error}");
    }

    #[test]
    fn ifccad_read_keeps_malformed_input_distinct_from_missing_drawing() {
        let error = read_external(&document::Ifccad, b"{broken").unwrap_err();
        assert!(error.contains("could not be read"), "{error}");
        assert!(
            !error.contains("does not contain an IFCCAD drawing"),
            "{error}"
        );
        assert!(error.contains("Details:"), "{error}");
    }

    #[test]
    fn ifccad_read_explains_unsupported_profile_and_preserves_reader_details() {
        let (bytes, _) = document::Ifccad.write(&Document::new()).unwrap();
        // Change only the explicit profile version; retain all real writer output.
        let text = String::from_utf8(bytes).unwrap();
        let start = text.find("\"profileVersion\"").unwrap();
        let value_start = start + text[start..].find(':').unwrap() + 1;
        let quote_start = value_start + text[value_start..].find('"').unwrap();
        let quote_end = quote_start + 1 + text[quote_start + 1..].find('"').unwrap();
        let changed = format!("{}999.0.0{}", &text[..quote_start + 1], &text[quote_end..]);
        let error = read_external(&document::Ifccad, changed.as_bytes()).unwrap_err();
        assert!(
            error.contains("unsupported IFCCAD profile version"),
            "{error}"
        );
        assert!(error.contains("999.0.0"), "{error}");
        assert!(error.contains("Details:"), "{error}");
    }

    #[test]
    fn ifccad_read_accepts_empty_and_populated_production_output() {
        for doc in [Document::new(), sample_document()] {
            let (bytes, _) = document::Ifccad.write(&doc).unwrap();
            let read = read_external(&document::Ifccad, &bytes).unwrap();
            // The importer may add a model viewport helper to an empty drawing.
            let geometry_count = |doc: &Document| {
                doc.entities()
                    .filter(|e| matches!(e, EntityType::Point(_) | EntityType::Line(_)))
                    .count()
            };
            assert_eq!(geometry_count(&read.document), geometry_count(&doc));
        }
    }

    // The sidecar is the whole reason documents don't lose raw DWG storage
    // fields when they cross the worker boundary: serde skips them, so
    // encode → decode must restore every one.
    #[test]
    fn request_round_trip_restores_runtime_fields() {
        let doc = sample_document();
        let encoded = encode_request(&doc, "dwg").expect("encode");
        let (decoded, ext) = decode_request(&encoded).expect("decode");
        assert_eq!(ext, "dwg");
        assert_eq!(decoded.entities().count(), 2);
        let point = decoded
            .entities()
            .find(|e| matches!(e, EntityType::Point(_)))
            .expect("point survived");
        let common = point.common();
        assert_eq!(common.layer, "RUNTIME-FIELDS");
        assert_eq!(common.linetype_handle.map(|h| h.value()), Some(0xABCD));
        assert_eq!(common.color_book_handle.map(|h| h.value()), Some(0x101));
        assert_eq!(common.material_flags, 0b11);
        assert_eq!(common.material_handle.map(|h| h.value()), Some(0x202));
        assert_eq!(common.plotstyle_flags, 0b11);
        assert_eq!(common.plotstyle_handle.map(|h| h.value()), Some(0x303));
        assert_eq!(common.shadow_flags, 7);
        assert_eq!(common.entity_mode, Some(2));
        assert!(common.has_ds_data);
        assert_eq!(
            common.graphic_data.as_deref(),
            Some(&[0xDE, 0xAD, 0xBE, 0xEF][..])
        );
    }

    #[test]
    fn response_round_trip_ok_and_err() {
        let ok = decode_response(&encode_response(Ok(vec![1, 2, 3])).expect("encode"))
            .expect("decode")
            .expect("inner ok");
        assert_eq!(ok, vec![1, 2, 3]);
        let err =
            decode_response(&encode_response(Err("writer failed".to_string())).expect("encode"))
                .expect("decode")
                .expect_err("inner err");
        assert_eq!(err, "writer failed");
    }

    #[test]
    fn response_rejects_foreign_protocol_version() {
        let stale =
            bincode::serialize(&(PROTOCOL_VERSION - 1, Ok::<Vec<u8>, String>(vec![]))).unwrap();
        assert!(decode_response(&stale).is_err());
    }

    #[test]
    fn request_rejects_foreign_protocol_version() {
        let stale = bincode::serialize(&(
            PROTOCOL_VERSION - 1,
            "dwg",
            Document::new(),
            Vec::<EntityRuntimeFields>::new(),
        ))
        .unwrap();
        assert!(decode_request(&stale).is_err());
    }

    // The ext dispatch both save paths (inline fallback and worker) share:
    // `dxf` must produce an ASCII DXF, anything else the DWG sentinel.
    #[test]
    fn serialize_document_picks_format_by_extension() {
        let mut doc = Document::new();
        doc.version = document::DxfVersion::AC1032;
        let dxf = serialize_document(&doc, "dxf").expect("dxf bytes");
        assert!(!dxf.is_empty());
        assert!(
            dxf.starts_with(b"  0") || dxf.starts_with(b"0\n"),
            "not a DXF header"
        );
        let dwg = serialize_document(&doc, "dwg").expect("dwg bytes");
        assert!(dwg.starts_with(b"AC10"), "not a DWG sentinel");
        // Case-insensitive: the tab state and save dialog both pass through.
        let dwg_upper = serialize_document(&doc, "DWG").expect("dwg bytes");
        assert!(dwg_upper.starts_with(b"AC10"));
    }

    // The worker path must serialize to the same bytes the inline fallback
    // would — the whole point of sharing this implementation.
    #[test]
    fn serialize_document_is_deterministic_across_calls() {
        let doc = sample_document();
        let a = serialize_document(&doc, "dxf").expect("bytes a");
        let b = serialize_document(&doc, "dxf").expect("bytes b");
        assert_eq!(a, b);
    }

    #[test]
    fn crafted_huge_length_bincode_payload_is_rejected_without_oom() {
        let mut crafted = Vec::new();
        crafted.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        crafted.extend_from_slice(&0u32.to_le_bytes()); // Ok variant
        crafted.extend_from_slice(&(u64::MAX / 2).to_le_bytes()); // forged Vec<u8> len
        assert!(decode_response(&crafted).is_err());
        assert!(decode_request(&crafted).is_err());
    }
}

mod xref_sources;
pub use xref_sources::{
    ExternalDrawingSnapshot, ExternalReferenceKind, ExternalReferenceRow, SourceRegistryCheckpoint,
};
