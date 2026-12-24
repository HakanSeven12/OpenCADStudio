//! Production byte readers for drawing sources; no path resolution or merging.
use super::{Arc, PathBuf, XrefRead};
use document::ifccad::IfccadExternalSourceFormat;

pub(super) fn inferred_format(bytes: &[u8]) -> IfccadExternalSourceFormat {
    if bytes.starts_with(b"AC10") {
        IfccadExternalSourceFormat::Dwg
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
        || bytes.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{')
        || bytes.first().is_some_and(|byte| byte >> 5 == 5)
    {
        IfccadExternalSourceFormat::Ifccad
    } else {
        IfccadExternalSourceFormat::Dxf
    }
}

pub(super) fn read(
    name: &str,
    bytes: &[u8],
    format: IfccadExternalSourceFormat,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    let mut content = None;
    let mut context = None;
    let outcome = match format {
        IfccadExternalSourceFormat::Dwg => {
            let file_len = bytes.len() as u64;
            let mut reader = document::DwgReader::from_stream_with_options(
                std::io::Cursor::new(bytes.to_vec()),
                ocs_save::dwg_read_options(false, file_len),
            );
            if let Some(progress) = progress {
                reader.set_progress_callback(progress);
            }
            reader
                .read_with_stats()
                .map_err(|error| ocs_save::dwg_read_error_message(&error, file_len))
        }
        IfccadExternalSourceFormat::Dxf => {
            document::DxfReader::from_reader(std::io::Cursor::new(bytes.to_vec()))
                .and_then(|reader| reader.read_with_stats())
                .map_err(|error| error.to_string())
        }
        IfccadExternalSourceFormat::Ifccad => ocs_save::read_ifccad_source(bytes).map(|source| {
            content = Some(source.content);
            context = Some(source.context);
            source.outcome
        }),
        IfccadExternalSourceFormat::Ifc => Err("An IFC XREF requires an IFC view recipe".into()),
        IfccadExternalSourceFormat::Shx
        | IfccadExternalSourceFormat::Font
        | IfccadExternalSourceFormat::Ctb
        | IfccadExternalSourceFormat::Stb
        | IfccadExternalSourceFormat::DataFile
        | IfccadExternalSourceFormat::Image => {
            Err("External file resources cannot be loaded as XREF drawings".into())
        }
    }
    .and_then(|outcome| {
        if !outcome.stats.has_usable_drawing_data() {
            return Err("Source has no readable drawing records".into());
        }
        Ok(outcome)
    });
    XrefRead {
        root_stamp: None,
        resolved: Some(PathBuf::from(name)),
        outcome: Some(outcome),
        source_sha256: None,
        content,
        context,
        resource_id: None,
        nested_rows: Vec::new(),
        graph_diagnostics: Vec::new(),
        session_hidden: Default::default(),
        guard: None,
        circular_root: false,
        ifc_reload: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_resources_are_not_parsed_as_xref_drawings() {
        for format in [
            IfccadExternalSourceFormat::Shx,
            IfccadExternalSourceFormat::Font,
            IfccadExternalSourceFormat::Ctb,
            IfccadExternalSourceFormat::Stb,
            IfccadExternalSourceFormat::DataFile,
            IfccadExternalSourceFormat::Image,
        ] {
            let result = read("file.dwg", b"AC1032", format, None);
            assert!(result
                .outcome
                .unwrap()
                .unwrap_err()
                .contains("cannot be loaded as XREF"));
        }
    }
}
