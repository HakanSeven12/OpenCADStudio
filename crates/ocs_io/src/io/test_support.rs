//! Helpers the file code's tests share with the application's tests of it:
//! small drawings, scratch paths, a save-and-reopen round trip, and an
//! in-memory source of external references.

use crate::io::xref::graph::*;
use crate::io::{load_bytes, save_to_bytes};
use document::objects::Scale;
use document::entities::{Dimension, DimensionLinear, Insert, Line};
use document::tables::{BlockRecord, Layer as DocLayer};
use document::types::Vector3;
use document::{Document, DxfVersion, EntityType};
use rustc_hash::FxHashMap as HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub fn source(children: &[(&str, bool)]) -> Arc<ParsedXrefSource> {
    let mut doc = Document::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0., 0., 0., 1., 0., 0.)))
        .unwrap();
    for (name, overlay) in children {
        let mut br = BlockRecord::new(*name);
        br.handle = doc.allocate_handle();
        br.block_entity_handle = doc.allocate_handle();
        br.block_end_handle = doc.allocate_handle();
        br.flags.is_xref = true;
        br.flags.is_xref_overlay = *overlay;
        br.xref_path = name.to_string();
        doc.block_records.add(br).unwrap();
        doc.add_entity(EntityType::Insert(Box::new(Insert::new(*name, Vector3::ZERO))))
            .unwrap();
    }
    Arc::new(ParsedXrefSource {
        document: doc,
        context: None,
        content: None,
        path: PathBuf::from("/project/source.dwg"),
        unavailable: false,
    })
}

#[derive(Default)]
pub struct Access {
    pub sources: HashMap<XrefResourceId, Arc<ParsedXrefSource>>,
    pub reads: usize,
}

pub fn id(name: &str) -> XrefResourceId {
    XrefResourceId::Desktop(name.into())
}

impl XrefResourceAccess for Access {
    fn resolve(
        &mut self,
        _: &XrefResourceId,
        _: &ParsedXrefSource,
        edge: &XrefEdge,
    ) -> Result<XrefResourceId, String> {
        let id = id(&edge.locator);
        if self.sources.contains_key(&id) {
            Ok(id)
        } else {
            Err("Source not found".into())
        }
    }
    fn read(
        &mut self,
        id: &XrefResourceId,
        _: &ParsedXrefSource,
        _: &XrefEdge,
    ) -> Result<Arc<ParsedXrefSource>, String> {
        self.reads += 1;
        self.sources
            .get(id)
            .cloned()
            .ok_or("Source not found".into())
    }
}

pub fn drawing_with_layers() -> Document {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    for name in ["COARSE", "FINE"] {
        let mut layer = DocLayer::new(name);
        layer.handle = doc.allocate_handle();
        doc.layers.add(layer).unwrap();
    }
    doc
}

/// Tests run in parallel, so each gets its own file.
pub fn saved_path(test: &str, version: DxfVersion) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "ocs_plotflag_{test}_{}_{}.dwg",
        version.as_str(),
        std::process::id()
    ))
}

/// A drawing saved to DXF at this annotation scale, and opened again. A DXF
/// holds the current scale only in its variable dictionary.
pub fn reopened_at(name: &str, scale: Option<Scale>) -> Document {
    let mut doc = Document::new();
    if let Some(scale) = scale {
        crate::entities::annotative::ensure_scale_object(&mut doc, &scale);
    }
    doc.header.current_annotation_scale = name.to_string();
    let bytes = save_to_bytes(&doc, "dxf", document::DxfVersion::AC1027).expect("save");
    load_bytes("drawing.dxf", bytes).expect("open")
}

pub fn batch_dimension_document(x: f64) -> (Document, document::Handle) {
    let mut doc = Document::new();
    crate::io::linetypes::populate_document(&mut doc);
    let mut dim =
        DimensionLinear::new(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 10.0, 0.0, 0.0));
    dim.definition_point = Vector3::new(x + 5.0, 7.0, 0.0);
    dim.base.common.handle = doc.allocate_handle();
    let handle = dim.base.common.handle;
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
        .unwrap();
    (doc, handle)
}
