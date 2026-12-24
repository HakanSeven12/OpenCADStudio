//! IFCCAD filename aliases and context for failed production IFCX reads.
//! Diagnostic inspection never accepts a file.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

use document::{Document, Error, Format, Loss};
use document::ifccad::{
    load_ifccad_drawing, IfccadEncoding, IfccadExternalSourceFormat, IfccadStorage, LoadedIfccadDrawing,
};
use serde_json::Value;

use super::WriteRefusal;

/// State owned by one open tab, shared with that tab's save snapshots.
#[derive(Clone, Debug, Default)]
pub struct IfccadSession(
    // Shared with a running save, which converts from it without the lock.
    // Empty until the drawing is an IFCCAD file.
    Arc<Mutex<Option<Arc<document::IfccadRoundtripContext>>>>,
    Arc<BTreeMap<document::Handle, document::ifccad::IfccadExternalSource>>,
    pub(crate) Arc<Mutex<super::xref_sources::XrefSourceRegistry>>,
    pub(crate) Arc<Mutex<BTreeMap<document::ifccad::IfccadExternalSourceId, String>>>,
    // Copied into each save snapshot. A cancelled save must not mutate the tab.
    Option<IfccadStorage>,
    // Set on a writer snapshot only. A preview is not permission to drop
    // additional data discovered after preparing the destination.
    Option<Vec<String>>,
);

/// Explicit browser choice, scoped to one open drawing and stored locator.
#[derive(Clone, Debug)]
pub struct ExternalSourceBytes {
    pub resource_id: u64,
    pub file_name: String,
    pub bytes: Arc<Vec<u8>>,
}

impl IfccadSession {
    fn context(&self) -> Option<Arc<document::IfccadRoundtripContext>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner()).clone()
    }

    /// The session a save writes with. The first IFCCAD save of a drawing fills
    /// a context of its own, for [`Self::adopt`]: an autosave, a copy or a save
    /// that fails leaves the drawing what it was.
    pub fn for_save(session: Option<&Self>, path: &std::path::Path) -> Option<Self> {
        let ifccad = path.extension().and_then(|ext| ext.to_str()).is_some_and(super::is_ifccad_extension);
        if !ifccad || session.is_some_and(Self::has_native_context) {
            return session.cloned();
        }
        let mut session = session.cloned().unwrap_or_default();
        session.0 = Default::default();
        Some(session)
    }

    /// The drawing is now the file `saved` was written to.
    pub fn adopt(session: &mut Option<Self>, saved: Option<Self>) {
        let Some(saved) = saved.filter(Self::has_native_context) else { return };
        let session = session.get_or_insert_with(Default::default);
        if !session.has_native_context() {
            session.0 = saved.0;
        }
    }

    /// Give a drawing that is no file yet the context to keep a source of any
    /// format.
    pub fn start(session: &mut Option<Self>, doc: &Document) -> Result<(), String> {
        let context = document::IfccadRoundtripContext::for_document(doc).map_err(|error| error.to_string())?;
        session.get_or_insert_with(Default::default).0 = Arc::new(Mutex::new(Some(Arc::new(context))));
        Ok(())
    }

    pub fn set_reviewed_losses(&mut self, messages: Vec<String>) {
        self.5 = Some(messages);
    }

    /// Whether the writer may drop `losses`: all of them once the user allowed
    /// it, else only those the user has seen for this file.
    fn check_review(&self, losses: &[Loss], allow_loss: bool) -> Result<(), WriteRefusal> {
        let messages = super::save_warning_messages(losses);
        let accepted = match &self.5 {
            Some(approved) => messages.iter().all(|message| approved.contains(message)),
            None => allow_loss || messages.is_empty(),
        };
        if accepted {
            Ok(())
        } else {
            Err(WriteRefusal::Losses(messages))
        }
    }

    pub fn storage(&self) -> Option<IfccadStorage> {
        self.4
    }

    pub fn set_storage(&mut self, storage: IfccadStorage) {
        self.4 = Some(storage);
    }

    /// Last successfully loaded identity belongs to this tab, even when two
    /// native files share a name/header and allocate the same local source IDs.
    pub fn observe_external_source_guid(
        &self,
        handle: document::Handle,
        guid: &str,
    ) -> Option<bool> {
        let source = self.external_source(handle)?;
        if source.source.format() == document::ifccad::IfccadExternalSourceFormat::Ifccad {
            return Some(false);
        }
        let Some(loaded) = document::ifccad::normalize_ifccad_fingerprint_guid(guid) else {
            return Some(false);
        };
        let fingerprint_guid = source.source.fingerprint_guid().map(str::to_owned);
        let previous = self
            .3
            .lock()
            .ok()?
            .insert(source.id, loaded.clone())
            .or(fingerprint_guid);
        Some(previous.is_some_and(|previous| previous != loaded))
    }
    pub fn external_source_bytes(
        &self,
        handle: document::Handle,
        path: &str,
    ) -> Option<ExternalSourceBytes> {
        let source = self.external_source(handle)?;
        self.resource_binding(1, source.id.0, path)
    }

    pub fn bind_external_source_bytes(
        &self,
        handle: document::Handle,
        path: &str,
        file_name: String,
        bytes: Arc<Vec<u8>>,
    ) -> Result<(), String> {
        let source = self
            .external_source(handle)
            .ok_or("Unknown native external source")?;
        self.bind_resource_bytes(1, source.id.0, path, file_name, bytes)
            .map(|_| ())
    }

    pub(crate) fn source_by_id(&self, id: u64) -> Option<document::ifccad::IfccadExternalSource> {
        self.context()?
            .external_source_definitions()
            .find(|(_, s)| s.id.0 == id)
            .map(|(_, s)| s.clone())
    }

    pub fn has_native_context(&self) -> bool {
        self.context().is_some()
    }

    pub fn external_source(
        &self,
        handle: document::Handle,
    ) -> Option<document::ifccad::IfccadExternalSource> {
        self.context()?.external_source(handle).cloned()
    }

    /// Remember source metadata read during an explicit native attachment.
    pub fn register_external_source(
        &self,
        doc: &Document,
        handle: document::Handle,
        content: document::ifccad::IfccadExternalSourceContent,
    ) -> Result<(), String> {
        let mut context = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let Some(context) = context.as_mut() else {
            return Ok(());
        };
        let record = doc
            .block_records
            .iter()
            .find(|r| r.handle == handle)
            .ok_or("XREF definition is unavailable")?;
        Arc::make_mut(context)
            .register_external_source(
                handle,
                record.name.clone(),
                record.xref_path.clone(),
                content,
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// A changed source basis/unit needs an explicit placement reassessment.
    /// A changed GUID alone continues through the shared DWG warning policy.
    pub fn check_external_source_reload(
        &self,
        handle: document::Handle,
        content: &document::ifccad::IfccadExternalSourceContent,
    ) -> Result<(), String> {
        let Some(source) = self.external_source(handle) else {
            return Ok(());
        };
        if source.source.format() != content.format()
            || source.source.base_point() != content.base_point()
            || source
                .source
                .insertion_unit()
                .is_some_and(|unit| Some(unit) != content.insertion_unit())
        {
            return Err(format!("XREF {}: source format, base point or insertion unit changed; reassess placement and scale before reloading",source.name));
        }
        Ok(())
    }

    /// Restore external definition metadata in a disposable CAD save copy.
    pub fn prepare_cad_external_sources(&self, doc: &mut Document) -> Result<(), String> {
        let Some(context) = self.context() else {
            return Ok(());
        };
        let sources = doc
            .block_records
            .iter()
            .filter_map(|r| {
                if !r.flags.is_xref {
                    return None;
                }
                Some(
                    context
                        .external_source_for_path(r.handle, &r.xref_path)
                        .map(|source| {
                            source
                                .map(|s| (r.handle, r.block_entity_handle, r.xref_path.clone(), s))
                        }),
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        for (handle, marker, path, source) in sources.into_iter().flatten() {
            // IFC definitions use their own recipe/continuity CAD mapping, not
            // the DWG source-basis and FileDepList preparation below.
            if source.source.format() == document::ifccad::IfccadExternalSourceFormat::Ifc {
                continue;
            }
            if source.source.format() != document::ifccad::IfccadExternalSourceFormat::Dwg {
                return Err(needs_a_dwg(&source.name));
            }
            let base_point = source
                .source
                .base_point()
                .ok_or("XREF source lacks a drawing base point")?;
            let fingerprint_guid = source.source.fingerprint_guid();
            let base = document::Vector3::new(base_point[0], base_point[1], base_point[2]);
            if let Some(record) = doc.block_records.iter_mut().find(|r| r.handle == handle) {
                record.base_point = base;
            }
            if let Some(document::EntityType::Block(block)) = doc.get_entity_mut(marker) {
                block.base_point = base;
            }
            if let Some(guid) = fingerprint_guid {
                let dependency = doc
                    .file_dependencies
                    .iter_mut()
                    .find(|d| d.feature.eq_ignore_ascii_case("Acad:XRef") && d.file_name == path);
                if let Some(dependency) = dependency {
                    dependency.fingerprint_guid =
                        Some(format!("{{{}}}", guid.to_ascii_uppercase()));
                } else {
                    doc.file_dependencies
                        .push(document::acadrust::document::FileDependency {
                            feature: "Acad:XRef".into(),
                            file_name: path,
                            found_path: String::new(),
                            fingerprint_guid: Some(format!("{{{}}}", guid.to_ascii_uppercase())),
                            version_guid: None,
                            timestamp: 0,
                            file_size: 0,
                            affects_graphics: true,
                            reference_count: 1,
                        });
                }
            }
        }
        Ok(())
    }

    pub fn bind_plot_style(
        &mut self,
        layout: document::Handle,
        source: document::ifccad::IfccadExternalSource,
    ) {
        Arc::make_mut(&mut self.1).insert(layout, source);
    }

    pub fn check_cad_plot_style_bindings(&self, doc: &Document) -> Result<(), String> {
        document::Ifccad
            .validate_cad_plot_style_sources(doc.objects.iter().filter_map(|(handle, object)| {
                let document::objects::ObjectType::Layout(layout) = object else {
                    return None;
                };
                let source = self.1.get(handle)?;
                document::external_source_cad_path(source)
                    .ok()
                    .filter(|path| path.eq_ignore_ascii_case(&layout.plot_style_sheet))
                    .map(|_| (layout.name.as_str(), source))
            }))
            .map_err(|error| error.to_string())
    }

    /// The external plot table declared by the IFCCAD file for this CAD layout.
    pub fn plot_style_source(
        &self,
        doc: &Document,
        layout_name: &str,
        file_name: &str,
    ) -> Option<&document::ifccad::IfccadExternalSource> {
        let layout = ifccad_plot_layout(doc, layout_name)?;
        self.1.get(&layout).filter(|source| {
            document::external_source_cad_path(source)
                .is_ok_and(|path| path.eq_ignore_ascii_case(file_name))
        })
    }

    /// Human-readable notices for preserved content that has no CAD geometry.
    pub fn blocked_entities(&self) -> Vec<(u64, String)> {
        let Some(context) = self.context() else {
            return Vec::new();
        };
        context
            .blocked_entities()
            .map(|(id, reason)| (id, reason.to_owned()))
            .collect()
    }

    /// Whether retained roots lack CAD geometry (diagnostics only).
    /// Save decisions must use `requires_ifccad_preservation` with the live document.
    pub fn has_blocked_entities(&self) -> bool {
        self.context().is_some_and(|context| context.blocked_entities().next().is_some())
    }

    /// Whether a CAD save or recovery snapshot would omit retained source data.
    /// Reassess the live document after edits, deletion and undo/redo.
    pub fn requires_ifccad_preservation(&self, doc: &Document) -> bool {
        self.context().is_some_and(|context| context.requires_ifccad_preservation(doc))
    }

    /// Prevent a save to a format that cannot carry the session's retained roots.
    pub fn check_destination(&self, doc: &Document, ext: &str) -> Result<(), String> {
        if matches!(
            ext.to_ascii_lowercase().as_str(),
            "dxf" | "dwg" | "dwt" | "dws"
        ) {
            self.check_cad_plot_style_bindings(doc)?;
            for record in doc.block_records.iter().filter(|r| r.flags.is_xref) {
                if let Some(source) = self.external_source(record.handle) {
                    if source.source.format() != document::ifccad::IfccadExternalSourceFormat::Dwg {
                        return Err(needs_a_dwg(&source.name));
                    }
                }
            }
            document::validate_cad_external_sources(doc).map_err(|e| e.to_string())?;
        }
        if super::is_ifccad_extension(ext) || !self.requires_ifccad_preservation(doc) {
            Ok(())
        } else {
            Err("This drawing has retained IFCCAD content. Save it as .ifccad to keep that content.".into())
        }
    }

    /// Convert `doc`. `allow_loss` is `None` for a preview, which changes
    /// nothing in the session.
    pub(super) fn export(
        &self,
        doc: &Document,
        allow_loss: Option<bool>,
    ) -> Result<document::IfccadExportOutcome, WriteRefusal> {
        let base = self.context();
        let mut candidate = match &base {
            Some(context) => (**context).clone(),
            None => document::IfccadRoundtripContext::for_document(doc).map_err(|e| e.to_string())?,
        };
        for (handle, source) in self.1.iter() {
            let Some(document::objects::ObjectType::Layout(layout)) = doc.objects.get(handle)
            else {
                continue;
            };
            if source.source.sha256().is_some()
                && document::external_source_cad_path(source)
                    .is_ok_and(|path| path.eq_ignore_ascii_case(&layout.plot_style_sheet))
            {
                candidate
                    .bind_plot_style_source(*handle, source)
                    .map_err(|e| e.to_string())?;
            }
        }
        let result = document::Ifccad
            .export_ifccad_preserving(doc, &mut candidate)
            .map_err(|e| e.to_string())?;
        if let Some(allow_loss) = allow_loss {
            self.check_review(&result.losses, allow_loss)?;
            let mut context = self.0.lock().unwrap_or_else(|error| error.into_inner());
            // A reference attached during the save stays: the next save
            // remembers what this one wrote.
            if context.as_ref().map(Arc::as_ptr) == base.as_ref().map(Arc::as_ptr) {
                *context = Some(Arc::new(candidate));
            }
        }
        Ok(result)
    }
}

fn ifccad_plot_layout(doc: &Document, name: &str) -> Option<document::Handle> {
    doc.objects
        .iter()
        .find_map(|(handle, object)| match object {
            document::objects::ObjectType::Layout(layout)
                if layout.name.eq_ignore_ascii_case(name) =>
            {
                Some(*handle)
            }
            _ => None,
        })
}

/// Parsed native source with its owning drawing context; no external IO.
#[derive(Debug)]
pub struct IfccadSourceRead {
    pub outcome: document::ReadOutcome,
    pub content: document::ifccad::IfccadExternalSourceContent,
    pub context: document::IfccadRoundtripContext,
}

pub fn read_ifccad_source(bytes: &[u8]) -> Result<IfccadSourceRead, String> {
    let read = || -> Result<_, Error> {
        let loaded = load_ifccad_drawing(bytes)?;
        let content = document::loaded_ifccad_external_source_content(&loaded);
        let (outcome, context) = document::Ifccad.import_loaded_ifccad_preserving(&loaded)?;
        Ok(IfccadSourceRead {
            outcome: super::external_read_outcome(outcome.document, outcome.losses),
            content,
            context,
        })
    };
    read().map_err(|error| error.to_string())
}

/// Read IFCCAD for a drawing tab. A context is needed while it retains roots.
pub fn read_ifccad_for_edit(
    bytes: &[u8],
) -> Result<(document::ReadOutcome, Option<IfccadSession>), String> {
    let read = || -> Result<_, Error> {
        let loaded = load_ifccad_drawing(bytes)?;
        let (outcome, context) = document::Ifccad.import_loaded_ifccad_preserving(&loaded)?;
        let drawing = loaded.document();
        let layouts = std::iter::once((drawing.model.id, "Model")).chain(
            drawing
                .paper_layouts
                .iter()
                .map(|layout| (layout.id, layout.name.as_str())),
        );
        let sources = layouts
            .filter_map(|(id, name)| {
                let source = drawing.plot_styles.layout_sources.get(&id)?;
                Some((
                    ifccad_plot_layout(&outcome.document, name)?,
                    drawing
                        .external_sources
                        .iter()
                        .find(|s| s.id == *source)?
                        .clone(),
                ))
            })
            .collect();
        Ok((outcome, context, sources, loaded.storage()))
    };
    let (outcome, context, sources, storage) =
        read().map_err(|error| read_error(bytes, &error.to_string()))?;
    let session = Some(IfccadSession(
        Arc::new(Mutex::new(Some(Arc::new(context)))),
        Arc::new(sources),
        Default::default(),
        Default::default(),
        Some(storage),
        None,
    ));
    Ok((
        super::external_read_outcome(outcome.document, outcome.losses),
        session,
    ))
}

/// The drawing alone, for a block, a layer or a sheet out of it. A reference to
/// another IFCCAD drawing is no obstacle: only a DWG or DXF cannot hold it.
fn read_content(drawing: &LoadedIfccadDrawing) -> Result<(Document, Vec<Loss>), Error> {
    let refers_to_other_formats = drawing.document().external_sources.iter().any(|source| {
        source.source.base_point().is_some() && source.source.format() != IfccadExternalSourceFormat::Dwg
    });
    if !refers_to_other_formats {
        let result = document::Ifccad.import_loaded_ifccad(drawing)?;
        return Ok((result.document, result.losses));
    }
    let (result, context) = document::Ifccad.import_loaded_ifccad_preserving(drawing)?;
    if context.requires_ifccad_preservation(&result.document) {
        return Err("this drawing has content that only a drawing tab can keep".into());
    }
    Ok((result.document, result.losses))
}

/// Refuse a DWG or DXF of a drawing read without its session when it refers to
/// an IFCCAD drawing.
pub fn check_cad_references(doc: &Document) -> Result<(), String> {
    let is_ifccad = |path: &str| {
        std::path::Path::new(path).extension().and_then(|ext| ext.to_str()).is_some_and(super::is_ifccad_extension)
    };
    if !doc.source_path.as_deref().is_some_and(is_ifccad) {
        return Ok(());
    }
    let mut references = doc.block_records.iter().filter(|r| r.flags.is_xref || r.flags.is_xref_overlay);
    match references.find(|record| is_ifccad(&record.xref_path)) {
        Some(record) => Err(needs_a_dwg(&record.name)),
        None => Ok(()),
    }
}

fn needs_a_dwg(reference: &str) -> String {
    format!("XREF {reference}: convert the external source to DWG before CAD export")
}

/// Application filenames; the underlying IFCX codec and file contents stay unchanged.
pub(super) struct IfccadFormat;

pub(super) struct IfccadCborFormat;

impl Format for IfccadCborFormat {
    fn name(&self) -> &str {
        "IFCCAD CBOR"
    }

    fn extensions(&self) -> &[&str] {
        &["cbor"]
    }

    fn read(&self, bytes: &[u8]) -> Result<(Document, Vec<Loss>), Error> {
        let drawing = load_ifccad_drawing(bytes)?;
        if drawing.storage().encoding != IfccadEncoding::Cbor || drawing.storage().compressed {
            return Err("Expected uncompressed IFCCAD CBOR".into());
        }
        read_content(&drawing)
    }

    fn write(&self, doc: &Document) -> Result<(Vec<u8>, Vec<Loss>), Error> {
        let result = document::Ifccad.export_ifccad(doc)?;
        let encoded = document::ifccad::encode_ifccad_cbor_document(&result.drawing)?;
        Ok((encoded.into_bytes(), result.losses))
    }
}

impl Format for IfccadFormat {
    fn name(&self) -> &str {
        document::Ifccad.name()
    }

    fn extensions(&self) -> &[&str] {
        &["ifccad"]
    }

    fn read(&self, bytes: &[u8]) -> Result<(Document, Vec<Loss>), Error> {
        read_content(&load_ifccad_drawing(bytes)?)
    }

    fn write(&self, document: &Document) -> Result<(Vec<u8>, Vec<Loss>), Error> {
        document::Ifccad.write(document)
    }
}

/// The same drawing as plain IFCX text, under the extension IFCX programs share.
pub(super) struct IfcxFormat;

impl Format for IfcxFormat {
    fn name(&self) -> &str {
        "IFCX"
    }

    fn extensions(&self) -> &[&str] {
        &["ifcx"]
    }

    fn read(&self, bytes: &[u8]) -> Result<(Document, Vec<Loss>), Error> {
        IfccadFormat.read(bytes)
    }

    fn write(&self, document: &Document) -> Result<(Vec<u8>, Vec<Loss>), Error> {
        IfccadFormat.write(document)
    }
}

// Ask the pinned writer for its profile instead of maintaining a second version constant.
static SUPPORTED_PROFILE: LazyLock<Option<String>> = LazyLock::new(|| {
    let (bytes, _) = document::Ifccad.write(&Document::new()).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    drawing_values(&value)?
        .values()
        .find_map(|drawing| drawing.get("profileVersion")?.as_str().map(str::to_owned))
});

fn drawing_values(value: &Value) -> Option<BTreeMap<&str, &Value>> {
    let mut drawings = BTreeMap::new();
    for node in value.get("data")?.as_array()? {
        let path = node.get("path")?.as_str()?;
        if let Some(drawing) = node
            .get("attributes")
            .and_then(|a| a.get("ifccad::drawing"))
        {
            // A later fragment replaces the same attribute, as in the production reader.
            drawings.insert(path, drawing);
        }
    }
    Some(drawings)
}

pub(super) fn read_error(bytes: &[u8], detail: &str) -> String {
    let context = serde_json::from_slice::<Value>(bytes).ok().and_then(|value| {
        let syntax = value.get("header")?.get("ifcxVersion")?.as_str()?;
        if syntax != "ifcx_alpha" {
            return Some(format!(
                "This file uses an unsupported IFCX version ({syntax}). This version of OCS supports the experimental IFCX alpha syntax."
            ));
        }
        value.get("imports")?.as_array()?;
        value.get("schemas")?.as_object()?;
        let drawings = drawing_values(&value)?;
        if drawings.is_empty() {
            return Some(
                "This file does not contain an IFCCAD drawing that Open CAD Studio can open. OCS currently supports IFCX files containing CAD drawing data in the experimental IFCCAD profile. Opening BIM models or generating drawings from BIM geometry is not yet supported. To try this feature, save a supported drawing as IFCCAD (.ifccad) and reopen it with the same OCS version."
                    .to_string(),
            );
        }
        if drawings.len() == 1 {
            let version = drawings.values().next()?.get("profileVersion")?.as_str()?;
            if let Some(supported) = SUPPORTED_PROFILE.as_deref() {
                if version != supported {
                    return Some(format!(
                        "This file uses an unsupported IFCCAD profile version ({version}). This version of OCS supports profile {supported}. Alpha file compatibility and migration are not guaranteed. Use the OCS version that created the file, or return to the original drawing."
                    ));
                }
            }
        }
        None
    }).unwrap_or_else(||
        "This IFCX / IFCCAD file could not be read. Its syntax or drawing data may be invalid or unsupported by this version of OCS.".to_string()
    );
    format!("{context}\n\nDetails: {detail}")
}
