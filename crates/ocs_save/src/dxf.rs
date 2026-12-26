//! Apply the same DXF policy to desktop files, byte buffers and XREFs.
use document::acadrust::DxfReader;
use document::{Document, DxfError, DxfReaderConfiguration, DxfVersion, DxfWriter, ReadOutcome};
use std::io::Cursor;

/// Use the underlying reader for its consuming builder, then convert the
/// complete outcome back to the shared model. Failsafe parsing never grants
/// permission to undo a change to a layer's dependency flag.
pub fn read_dxf(reader: DxfReader, failsafe: bool) -> Result<ReadOutcome, DxfError> {
    reader
        .with_configuration(DxfReaderConfiguration {
            failsafe,
            ..DxfReaderConfiguration::default()
        })
        .with_xref_layer_links()
        .read_with_stats()
        .map(Into::into)
}

/// Read an owned buffer without copying the worker's shared bytes.
pub fn read_dxf_bytes(
    bytes: impl AsRef<[u8]> + 'static,
    failsafe: bool,
) -> Result<ReadOutcome, DxfError> {
    read_dxf(DxfReader::from_reader(Cursor::new(bytes))?, failsafe)
}

/// The save pipeline has stamped the target version on the document. Only
/// an explicit R12 request uses the writer's separate, handle-free format.
pub fn dxf_writer(doc: &Document, requested: Option<DxfVersion>) -> DxfWriter<'_> {
    let writer = DxfWriter::new(doc);
    if requested == Some(DxfVersion::AC1009) {
        writer.with_version(DxfVersion::AC1009)
    } else if doc.version >= DxfVersion::AC1015 {
        writer.with_xref_layer_links()
    } else {
        writer
    }
}
