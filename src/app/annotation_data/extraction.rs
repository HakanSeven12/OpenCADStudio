//! Reading objects, properties and settings for a data extraction.

use super::*;

/// The objects the extraction reads from a drawing: model space objects
/// other than block definitions' own markers and the drawing of a table,
/// dimension or other object kept in an anonymous block (a table is one
/// object, not its lines and texts).
fn extraction_entities<'a>(
    doc: &'a Document,
    allowed_handles: Option<&'a BTreeSet<Handle>>,
) -> impl Iterator<Item = &'a EntityType> + 'a {
    let anonymous: BTreeSet<Handle> = doc
        .block_records
        .iter()
        .filter(|record| {
            let name = record.name.to_ascii_lowercase();
            name.starts_with('*')
                && !name.starts_with("*model_space")
                && !name.starts_with("*paper_space")
        })
        .map(|record| record.handle)
        .collect();
    doc.entities().filter(move |entity| {
        !matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_))
            && !anonymous.contains(&entity.common().owner_handle)
            && allowed_handles.is_none_or(|handles| handles.contains(&entity.common().handle))
    })
}

pub(super) fn collect_records(
    doc: &Document,
    path: Option<&Path>,
    allowed_handles: Option<&BTreeSet<Handle>>,
    allowed_names: &BTreeSet<String>,
    out: &mut Vec<ExtractionRecord>,
) {
    use crate::app::extraction_catalog as catalog;
    let facts = catalog::DrawingFacts::of(doc, path);
    for entity in extraction_entities(doc, allowed_handles) {
        let (name, _) = catalog::object_name(entity);
        if !allowed_names.contains(&name) {
            continue;
        }
        let values = catalog::properties(entity, doc)
            .into_iter()
            .map(|property| (property.key, catalog::value(entity, property.key, &facts, doc)))
            .collect();
        out.push(ExtractionRecord { name, values });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn is_drawing_file(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("dwg") || value.eq_ignore_ascii_case("dxf"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn collect_drawing_paths(
    path: &Path,
    recursive: bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    check_server(path)?;
    if path.is_file() {
        if is_drawing_file(path) {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }
    if !path.is_dir() {
        return Err(
            crate::t!("Data source not found: %{path}", path = path.display()).into_owned(),
        );
    }
    for entry in std::fs::read_dir(path).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let child = entry.path();
        if child.is_file() && is_drawing_file(&child) {
            out.push(child);
        } else if recursive && child.is_dir() {
            collect_drawing_paths(&child, true, out)?;
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn extraction_drawing_paths(state: &DataExtractionState) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for source in &state.source_files {
        collect_drawing_paths(Path::new(source), state.include_subfolders, &mut paths)?;
    }
    paths.sort_by_key(|path| path.to_string_lossy().to_ascii_lowercase());
    paths.dedup_by(|left, right| left == right);
    Ok(paths)
}

/// Visit the source drawings the extraction pipeline reads beyond the current
/// one. Native loads them from disk one at a time (folders walked
/// recursively), so only one foreign drawing is in memory at once; the web
/// reads the documents parsed at pick time from the in-session registry —
/// every listed source must have been picked, or it asks for the pick again.
pub(super) fn for_each_extraction_document(
    state: &DataExtractionState,
    mut visit: impl FnMut(&Document, Option<&Path>),
) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    for source in &state.source_files {
        let document = extraction_document(source).ok_or_else(|| {
            crate::tf!("Drawing not loaded in the browser: {name}.", name = source).into_owned()
        })?;
        visit(&document, None);
    }
    #[cfg(not(target_arch = "wasm32"))]
    for source in extraction_drawing_paths(state)? {
        let document = crate::io::load_file(&source)
            .map_err(|error| format!("{}: {error}", source.display()))?;
        visit(&document, Some(&source));
    }
    Ok(())
}

/// Per listed object: whether it is a block, how many there are, and the
/// properties it offers.
pub(super) type ObjectCatalog = BTreeMap<String, (bool, usize, Vec<crate::app::extraction_catalog::Property>)>;

pub(super) fn collect_object_catalog(
    doc: &Document,
    allowed_handles: Option<&BTreeSet<Handle>>,
    catalog: &mut ObjectCatalog,
) {
    for entity in extraction_entities(doc, allowed_handles) {
        let (name, block) = crate::app::extraction_catalog::object_name(entity);
        let entry = catalog.entry(name).or_insert((block, 0, Vec::new()));
        entry.1 += 1;
        for property in crate::app::extraction_catalog::properties(entity, doc) {
            if !entry.2.iter().any(|known| known.key == property.key) {
                entry.2.push(property);
            }
        }
    }
}

/// The extraction's rows: a header (Count, Name, then the chosen properties
/// in the order their objects list them), then one row per object, or per
/// group of identical objects when they are combined.
pub(super) fn extraction_preview(
    state: &DataExtractionState,
    current: &Document,
    current_path: Option<&Path>,
) -> Result<Vec<Vec<String>>, String> {
    let allowed_names = state
        .objects
        .iter()
        .filter(|value| value.checked)
        .map(|value| value.name.clone())
        .collect::<BTreeSet<_>>();
    let selected = state
        .selection_handles
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut records = Vec::new();
    match state.source {
        ExtractionSource::CurrentDrawing => {
            collect_records(current, current_path, None, &allowed_names, &mut records)
        }
        ExtractionSource::CurrentSelection => collect_records(
            current,
            current_path,
            Some(&selected),
            &allowed_names,
            &mut records,
        ),
        ExtractionSource::DrawingsAndFolders => {
            if state.include_current {
                collect_records(current, current_path, None, &allowed_names, &mut records);
            }
            for_each_extraction_document(state, |document, path| {
                collect_records(document, path, None, &allowed_names, &mut records);
            })?;
        }
    }
    let props = state
        .properties
        .iter()
        .filter(|value| value.checked && state.categories.contains(&value.category))
        .collect::<Vec<_>>();
    if props.is_empty() {
        return Err(crate::t!("Select at least one property.").into_owned());
    }
    let mut header = Vec::new();
    if state.show_count {
        header.push("Count".to_string());
    }
    if state.show_name {
        header.push("Name".to_string());
    }
    header.extend(props.iter().map(|value| value.name.clone()));
    let values_of = |record: &ExtractionRecord| {
        let mut values = Vec::new();
        if state.show_name {
            values.push(record.name.clone());
        }
        values.extend(props.iter().map(|value| record.value(&value.key)));
        values
    };
    let mut rows: Vec<(Vec<String>, usize)> = Vec::new();
    for record in &records {
        let values = values_of(record);
        if state.combine_identical {
            if let Some(row) = rows.iter_mut().find(|(known, _)| *known == values) {
                row.1 += 1;
                continue;
            }
        }
        rows.push((values, 1));
    }
    let mut output = vec![header];
    output.extend(rows.into_iter().map(|(values, count)| {
        if state.show_count {
            std::iter::once(count.to_string()).chain(values).collect()
        } else {
            values
        }
    }));
    Ok(output)
}

pub(in crate::app) fn rows_to_csv(rows: &[Vec<String>]) -> String {
    let mut csv = String::new();
    for row in rows {
        csv.push_str(
            &row.iter()
                .map(|value| csv_escape(value))
                .collect::<Vec<_>>()
                .join(","),
        );
        csv.push('\n');
    }
    csv
}

/// Writes the extraction rows as a workbook (.xlsx), comma-separated values
/// (.csv) or tab-separated text (.txt).
pub(crate) fn write_extraction_file(path: &Path, rows: &[Vec<String>]) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "xlsx" => xlsx_bytes(rows)?,
        "csv" => rows_to_csv(rows).into_bytes(),
        "txt" => (rows
            .iter()
            .map(|row| row.join("\t"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n")
            .into_bytes(),
        _ => {
            return Err(
                crate::t!("The external file must be an .xlsx, .csv or .txt file.").into_owned(),
            )
        }
    };
    #[cfg(target_arch = "wasm32")]
    {
        let name = path
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("extraction.{ext}"));
        crate::sys::download_bytes(&name, &bytes);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::write(path, bytes).map_err(|error| error.to_string())
    }
}

/// A one-sheet workbook holding the rows as text cells.
pub(crate) fn xlsx_bytes(rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    fn column_name(mut index: usize) -> String {
        let mut name = String::new();
        index += 1;
        while index > 0 {
            let rem = (index - 1) % 26;
            name.insert(0, (b'A' + rem as u8) as char);
            index = (index - 1) / 26;
        }
        name
    }
    fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    let mut sheet = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
    );
    for (r, row) in rows.iter().enumerate() {
        sheet.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, value) in row.iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            sheet.push_str(&format!(
                "<c r=\"{}{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                column_name(c),
                r + 1,
                escape(value)
            ));
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let parts = [
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>".to_string()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>".to_string()),
        ("xl/workbook.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>".to_string()),
        ("xl/_rels/workbook.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>".to_string()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        writer
            .start_file(name, options)
            .map_err(|error| error.to_string())?;
        writer
            .write_all(body.as_bytes())
            .map_err(|error| error.to_string())?;
    }
    Ok(writer
        .finish()
        .map_err(|error| error.to_string())?
        .into_inner())
}

/// The listed objects with what was checked before (new ones start checked),
/// each object's properties in name order, objects in name order.
pub(super) fn objects_from_catalog(
    catalog: ObjectCatalog,
    previous: &BTreeMap<String, bool>,
) -> Vec<crate::ui::window::annotation_data::ExtractionObject> {
    let mut objects: Vec<_> = catalog
        .into_iter()
        .map(|(name, (block, count, mut properties))| {
            properties.sort_by_key(|property| property.name.to_ascii_lowercase());
            crate::ui::window::annotation_data::ExtractionObject {
                checked: previous
                    .get(&name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(true),
                name,
                count,
                block,
                properties: properties
                    .into_iter()
                    .map(|property| {
                        (
                            property.key.to_string(),
                            property.name.to_string(),
                            property.category.to_string(),
                        )
                    })
                    .collect(),
            }
        })
        .collect();
    objects.sort_by_key(|object| object.name.to_ascii_lowercase());
    objects
}

/// The property list for the checked objects (each property once, in the
/// order the objects list them) and the categories to show, keeping what
/// was checked before; new properties start checked.
pub(super) fn extraction_properties(
    state: &DataExtractionState,
    previous: &BTreeMap<String, bool>,
) -> (
    Vec<crate::ui::window::annotation_data::ExtractionProperty>,
    BTreeSet<String>,
) {
    let mut properties: Vec<crate::ui::window::annotation_data::ExtractionProperty> = Vec::new();
    for object in state
        .objects
        .iter()
        .filter(|object| object.checked && state.shows_object(object))
    {
        for (key, name, category) in &object.properties {
            if properties.iter().any(|known| &known.key == key) {
                continue;
            }
            properties.push(crate::ui::window::annotation_data::ExtractionProperty {
                checked: previous.get(key).copied().unwrap_or(true),
                key: key.clone(),
                name: name.clone(),
                category: category.clone(),
            });
        }
    }
    // Every category is shown unless the user filtered it out.
    let categories = properties
        .iter()
        .map(|value| value.category.clone())
        .filter(|category| !state.hidden_categories.contains(category))
        .collect();
    (properties, categories)
}

/// Runs a saved extraction again on a drawing (DATALINKUPDATE on an
/// extraction table): the settings file's sources, objects, properties and
/// row options.
pub(crate) fn rerun_extraction(
    doc: &Document,
    doc_path: Option<&Path>,
    settings: &str,
) -> Result<Vec<Vec<String>>, String> {
    let mut state = DataExtractionState {
        settings_path: settings.to_string(),
        ..DataExtractionState::default()
    };
    load_extraction_settings(&mut state)?;
    let mut catalog = ObjectCatalog::new();
    match state.source {
        ExtractionSource::CurrentDrawing | ExtractionSource::CurrentSelection => {
            collect_object_catalog(doc, None, &mut catalog)
        }
        ExtractionSource::DrawingsAndFolders => {
            if state.include_current {
                collect_object_catalog(doc, None, &mut catalog);
            }
            for_each_extraction_document(&state, |document, _| {
                collect_object_catalog(document, None, &mut catalog);
            })?;
        }
    }
    let saved_objects = state.saved_objects.take().unwrap_or_default();
    let previous = catalog
        .keys()
        .map(|name| {
            (
                name.to_ascii_lowercase(),
                saved_objects.is_empty() || saved_objects.contains(name),
            )
        })
        .collect();
    state.objects = objects_from_catalog(catalog, &previous);
    let saved_properties = state.saved_properties.take().unwrap_or_default();
    let previous = state
        .objects
        .iter()
        .flat_map(|object| object.properties.iter())
        .map(|(key, _, _)| {
            (
                key.clone(),
                saved_properties.is_empty() || saved_properties.contains(key),
            )
        })
        .collect();
    let (properties, categories) = extraction_properties(&state, &previous);
    state.properties = properties;
    state.categories = categories;
    if state.source == ExtractionSource::CurrentSelection {
        state.source = ExtractionSource::CurrentDrawing;
    }
    extraction_preview(&state, doc, doc_path)
}

pub(super) fn save_extraction_settings(state: &DataExtractionState) -> Result<(), String> {
    if state.settings_path.trim().is_empty() {
        return Ok(());
    }
    let object_types = state
        .objects
        .iter()
        .filter(|value| value.checked)
        .map(|value| value.name.clone())
        .collect::<Vec<_>>();
    let properties = state
        .properties
        .iter()
        .filter(|value| value.checked)
        .map(|value| value.key.clone())
        .collect::<Vec<_>>();
    let value = serde_json::json!({
        "version": 1,
        "source": match state.source {
            ExtractionSource::CurrentDrawing => "currentDrawing",
            ExtractionSource::CurrentSelection => "currentSelection",
            ExtractionSource::DrawingsAndFolders => "drawingsAndFolders",
        },
        "includeCurrent": state.include_current,
        "includeSubfolders": state.include_subfolders,
        "sourceFiles": state.source_files,
        "objectTypes": object_types,
        "properties": properties,
        "combineIdentical": state.combine_identical,
        "showCount": state.show_count,
        "showName": state.show_name,
        "outputTable": state.output_table,
        "outputFile": state.output_file,
        "outputPath": state.output_path,
        "tableStyle": state.table_style,
        "tableTitle": state.table_title,
        "titleCellStyle": state.title_cell_style,
        "headerCellStyle": state.header_cell_style,
        "dataCellStyle": state.data_cell_style,
        "propertyHeaders": state.property_headers,
        "displayAllTypes": state.display_all_types,
        "blocksOnly": state.blocks_only,
        "attributedBlocksOnly": state.attributed_blocks_only,
        "inUseOnly": state.in_use_only,
        "hiddenCategories": state.hidden_categories,
    });
    let text = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    #[cfg(target_arch = "wasm32")]
    {
        // No filesystem to write to: hand the settings to the browser as a
        // download, mirroring the native write of the same JSON.
        let name = Path::new(state.settings_path.trim())
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extraction.dxex".into());
        crate::sys::download_bytes(&name, text.as_bytes());
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::write(&state.settings_path, text).map_err(|error| error.to_string())
    }
}

pub(super) fn load_extraction_settings(state: &mut DataExtractionState) -> Result<(), String> {
    let text = read_text_source(Path::new(state.settings_path.trim()))?;
    let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| error.to_string())?;
    if value["drawingDataExtractor"].is_object() {
        load_extractor_settings(state, &value);
        return Ok(());
    }
    state.source = match value["source"].as_str() {
        Some("currentSelection") => ExtractionSource::CurrentSelection,
        Some("currentDrawing") => ExtractionSource::CurrentDrawing,
        _ => ExtractionSource::DrawingsAndFolders,
    };
    let flag = |key: &str, current: bool| value[key].as_bool().unwrap_or(current);
    let text_of = |key: &str, current: &str| value[key].as_str().unwrap_or(current).to_string();
    let set_of = |key: &str| {
        value[key].as_array().map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect::<BTreeSet<_>>()
        })
    };
    state.include_current = flag("includeCurrent", state.include_current);
    state.include_subfolders = flag("includeSubfolders", state.include_subfolders);
    if let Some(files) = value["sourceFiles"].as_array() {
        state.source_files = files
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
    }
    state.saved_objects = set_of("objectTypes");
    state.saved_properties = set_of("properties");
    for item in &mut state.objects {
        if let Some(saved) = &state.saved_objects {
            item.checked = saved.is_empty() || saved.contains(&item.name);
        }
    }
    for item in &mut state.properties {
        if let Some(saved) = &state.saved_properties {
            item.checked = saved.is_empty() || saved.contains(&item.key);
        }
    }
    if let Some(hidden) = set_of("hiddenCategories") {
        state
            .categories
            .retain(|category| !hidden.contains(category));
        state.hidden_categories = hidden;
    }
    state.combine_identical = flag("combineIdentical", state.combine_identical);
    state.show_count = flag("showCount", state.show_count);
    state.show_name = flag("showName", state.show_name);
    state.output_table = flag("outputTable", state.output_table);
    state.output_file = flag("outputFile", state.output_file);
    state.output_path = text_of("outputPath", &state.output_path);
    state.table_style = text_of("tableStyle", &state.table_style);
    state.table_title = text_of("tableTitle", &state.table_title);
    state.title_cell_style = text_of("titleCellStyle", &state.title_cell_style);
    state.header_cell_style = text_of("headerCellStyle", &state.header_cell_style);
    state.data_cell_style = text_of("dataCellStyle", &state.data_cell_style);
    state.property_headers = flag("propertyHeaders", state.property_headers);
    state.display_all_types = flag("displayAllTypes", state.display_all_types);
    state.blocks_only = flag("blocksOnly", state.blocks_only);
    state.attributed_blocks_only = flag("attributedBlocksOnly", state.attributed_blocks_only);
    state.in_use_only = flag("inUseOnly", state.in_use_only);
    Ok(())
}

/// Settings in the layout other extraction tools write: the source files
/// under `drawingDataExtractor.settings.fileList`, the object types and the
/// report's columns (`strGlobalName`, the same keys these settings use;
/// flag 16 marks a hidden column), and the table output.
fn load_extractor_settings(state: &mut DataExtractionState, value: &serde_json::Value) {
    let settings = &value["drawingDataExtractor"]["settings"];
    let files = &settings["fileList"];
    let paths = |key: &str| {
        files[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["absolute"].as_str().or_else(|| entry.as_str()))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    state.source_files = paths("files").into_iter().chain(paths("folders")).collect();
    state.include_current = files["currentFile"].is_object();
    state.source = if state.source_files.is_empty() {
        ExtractionSource::CurrentDrawing
    } else {
        ExtractionSource::DrawingsAndFolders
    };
    state.saved_objects = Some(
        settings["selectedTypesAndProperties"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|kind| kind["displayName"].as_str().map(str::to_string))
            .collect(),
    );
    let report = &value["report"];
    let columns: Vec<&str> = report["ColLists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|column| column["flags"].as_i64().unwrap_or(0) & 16 == 0)
        .filter_map(|column| column["strGlobalName"].as_str())
        .collect();
    state.show_count = columns.contains(&"AcDxCount");
    state.show_name = columns.contains(&"AcDxObjectTypeName");
    state.saved_properties = Some(
        columns
            .into_iter()
            .filter(|key| !matches!(*key, "AcDxCount" | "AcDxObjectTypeName"))
            .map(str::to_string)
            .collect(),
    );
    if let Some(combine) = report["bInAggregateMode"].as_bool() {
        state.combine_identical = combine;
    }
    let output = &value["outputSettings"];
    let text_of = |key: &str, current: &str| output[key].as_str().unwrap_or(current).to_string();
    state.output_path = text_of("fileName", &state.output_path);
    state.output_file = !state.output_path.trim().is_empty();
    state.output_table = output["ouputFlags"]
        .as_i64()
        .map_or(state.output_table, |f| f & 2 != 0);
    state.table_style = text_of("tableStyleName", &state.table_style);
    state.table_title = text_of("tableTitle", &state.table_title);
    state.title_cell_style = text_of("titleCellStyle", &state.title_cell_style);
    state.header_cell_style = text_of("headerCellStyle", &state.header_cell_style);
    state.data_cell_style = text_of("dataCellStyle", &state.data_cell_style);
    if let Some(headers) = output["usePropertyNameAsColumnHeader"].as_bool() {
        state.property_headers = headers;
    }
}
