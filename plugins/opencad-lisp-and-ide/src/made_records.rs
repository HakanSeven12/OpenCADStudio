//! `entmake` of the symbol table records besides LAYER and DIMSTYLE (#5848), and
//! the space an entity is made in (#5851).

use super::*;
use ocs_plugin_api::host::codec::objects::ObjectType;
use ocs_plugin_api::host::{TableOperation, TextStyleConfig};

/// The tables whose records [`make`] answers for.
pub(super) fn is_table(kind: &str) -> bool {
    matches!(kind, "STYLE" | "LTYPE" | "APPID" | "UCS" | "VIEW" | "VPORT")
}

fn text(elist: &[(i16, DxfValue)], code: i16) -> Option<&str> {
    elist.iter().find_map(|(c, v)| match v {
        DxfValue::Str(s) if *c == code => Some(s.as_str()),
        _ => None,
    })
}

fn real(elist: &[(i16, DxfValue)], code: i16) -> Option<f64> {
    elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| dxf_to_f64(v))
}

fn int(elist: &[(i16, DxfValue)], code: i16) -> i64 {
    elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| dxf_to_i64(v)).unwrap_or(0)
}

fn point(elist: &[(i16, DxfValue)], code: i16) -> Option<[f64; 3]> {
    elist.iter().find_map(|(c, v)| match v {
        DxfValue::Point(p) if *c == code => Some(*p),
        _ => None,
    })
}

/// Makes the `table` record an `entmake` list describes, through the host.
pub(super) fn make(table: &str, elist: &[(i16, DxfValue)]) -> Result<u64, String> {
    let name = text(elist, 2)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| format!("entmake {table} needs a name (group 2)"))?
        .to_owned();
    let operation = match table {
        "STYLE" => style(name, elist),
        "LTYPE" => linetype(name, elist)?,
        "APPID" => TableOperation::AppIdCreate { name },
        "UCS" => TableOperation::UcsCreate {
            name,
            origin: point(elist, 10).unwrap_or_default(),
            x_axis: point(elist, 11).unwrap_or([1.0, 0.0, 0.0]),
            y_axis: point(elist, 12).unwrap_or([0.0, 1.0, 0.0]),
        },
        _ => {
            // `entmake` itself only gives nil, which does not say why.
            let refusal = format!("entmake: {table} records are not supported");
            let _ = with_host(|h| h.push_info(&refusal));
            return Err(refusal);
        }
    };
    with_host(|h| block_objects::table_op_synced(h, operation))
        .map_err(|e| e.to_string())?
        .map(|handle| handle.value())
}

fn style(name: String, elist: &[(i16, DxfValue)]) -> TableOperation {
    // The family of a TrueType font is in the xdata of ACAD.
    let family = extract_xdata_apps(elist).into_iter().flatten().find_map(|(app, values)| {
        app.eq_ignore_ascii_case("ACAD").then(|| text(&values, 1000).map(str::to_owned)).flatten()
    });
    let file = |code| text(elist, code).filter(|f| !f.trim().is_empty()).map(str::to_owned);
    let font_file = match file(3) {
        None if family.is_none() => Some("txt".to_owned()),
        font => font,
    };
    let generation = int(elist, 71);
    TableOperation::TextStyleCreate {
        config: TextStyleConfig {
            name,
            height: real(elist, 40),
            width_factor: real(elist, 41),
            oblique_angle: real(elist, 50),
            font_file,
            big_font_file: file(4),
            true_type_font: family,
            backward: Some(generation & 2 != 0),
            upside_down: Some(generation & 4 != 0),
            vertical: Some(int(elist, 70) & 4 != 0),
            annotative: None,
        },
    }
}

fn linetype(name: String, elist: &[(i16, DxfValue)]) -> Result<TableOperation, String> {
    let description = text(elist, 3).unwrap_or_default().to_owned();
    // Group 49 opens an element; what follows it, up to the next, is its own.
    let starts: Vec<usize> =
        elist.iter().enumerate().filter(|(_, (c, _))| *c == 49).map(|(i, _)| i).collect();
    let elements: Vec<&[(i16, DxfValue)]> = starts
        .iter()
        .enumerate()
        .map(|(n, &from)| &elist[from..starts.get(n + 1).copied().unwrap_or(elist.len())])
        .collect();
    let length = |element: &[(i16, DxfValue)]| real(element, 49).unwrap_or(0.0);
    if elements.iter().all(|element| int(element, 74) & 6 == 0) {
        let pattern = elements.iter().map(|element| length(element)).collect();
        return Ok(TableOperation::LinetypeCreate { name, description, pattern });
    }
    // Text in the pattern: as a `.lin` definition, the host's way to make one.
    let mut definition = format!("*{name},{description}\nA");
    for element in elements {
        definition += &format!(",{}", length(element));
        let flags = int(element, 74);
        if flags & 6 == 0 {
            continue;
        }
        let shown = text(element, 9)
            .filter(|t| flags & 2 != 0 && !t.contains(['"', '\n', '\r']))
            .ok_or("entmake LTYPE: a shape in the pattern is not supported")?;
        let style = element.iter().find_map(|(c, v)| match v {
            DxfValue::Handle(handle) if *c == 340 => Some(*handle),
            _ => None,
        });
        let style = with_document(|doc| {
            doc.text_styles
                .iter()
                .find(|s| Some(s.handle.value()) == style)
                .map_or_else(|| "Standard".to_owned(), |s| s.name.clone())
        })?;
        definition += &format!(
            ",[\"{shown}\",{style},S={},{}={},X={},Y={}]",
            real(element, 46).unwrap_or(1.0),
            if flags & 1 != 0 { "A" } else { "R" },
            real(element, 50).unwrap_or(0.0).to_degrees(),
            real(element, 44).unwrap_or(0.0),
            real(element, 45).unwrap_or(0.0),
        );
    }
    definition.push('\n');
    Ok(TableOperation::LinetypeLoad { definition })
}

/// The program's own linetypes.
const LINETYPES: &str = include_str!("../../../assets/linetypes/OpenCADStudio.lin");

/// Puts the program's linetype file in the Support folder, unless one is there.
pub(super) fn ensure_linetype_file() {
    let [support, _] = super::search_folders();
    let file = support.join("OpenCADStudio.lin");
    if !file.exists() && std::fs::create_dir_all(&support).is_ok() {
        let _ = std::fs::write(file, LINETYPES);
    }
}

/// The definition of linetype `name` in the text of a `.lin` file.
fn lin_definition(source: &str, name: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|line| {
        line.trim().strip_prefix('*').is_none_or(|head| {
            !head.split(',').next().unwrap_or_default().trim().eq_ignore_ascii_case(name.trim())
        })
    });
    let head = lines.next()?.trim();
    let pattern = lines
        .map(str::trim)
        .take_while(|line| !line.starts_with('*'))
        .find(|line| !line.is_empty() && !line.starts_with(";;"))?;
    Some(format!("{head}\n{pattern}\n"))
}

/// `vla-load`: linetype `name` from the `.lin` file `file`, by its path or in the
/// support folders. The standard files a drawing program comes with stand for
/// the program's own linetypes when they are not there.
pub(super) fn load_linetype(name: &str, file: &str) -> Result<(), String> {
    if with_document(|doc| doc.line_types.get(name).is_some())? {
        return Err(format!("linetype {name:?} already exists"));
    }
    let path = std::path::PathBuf::from(if cfg!(windows) { file.to_owned() } else { file.replace('\\', "/") });
    let found = std::iter::once(path.clone())
        .chain(path.file_name().into_iter().flat_map(|name| super::search_folders().map(|dir| dir.join(name))))
        .find(|candidate| candidate.is_file());
    let source = match found {
        Some(found) => super::read_lsp_text(&found).map_err(|e| format!("{file}: {e}"))?,
        None if ["acad.lin", "acadiso.lin", "OpenCADStudio.lin"]
            .iter()
            .any(|own| path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(own))) =>
        {
            LINETYPES.to_owned()
        }
        None => return Err(format!("linetype file {file:?} not found")),
    };
    let definition = lin_definition(&source, name)
        .ok_or_else(|| format!("linetype {name:?} is not in {file:?}"))?;
    super::table_op(TableOperation::LinetypeLoad { definition })
}

/// The space the layout name (410), or paper space (67) alone, gives an
/// entity: the block of that layout. `None` without either: the current one.
/// A layout the drawing does not have is refused.
pub(super) fn space(elist: &[(i16, DxfValue)]) -> Result<Option<Handle>, String> {
    let layout = text(elist, 410).map(str::trim).filter(|name| !name.is_empty());
    if layout.is_none() && int(elist, 67) != 1 {
        return Ok(None);
    }
    let on_model = layout.is_some()
        || with_host(|h| {
            matches!(h.system_variable("CTAB"), Some(HostSettingValue::Text(tab)) if tab == "Model")
        })
        .unwrap_or(false);
    with_document(|doc| {
        let record = |name: &str| {
            doc.block_records.iter().find(|r| r.name.eq_ignore_ascii_case(name)).map(|r| r.handle)
        };
        match layout {
            Some(name) if name.eq_ignore_ascii_case("Model") => Ok(record("*Model_Space")),
            Some(name) => doc
                .objects
                .values()
                .find_map(|object| match object {
                    ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(name) => {
                        Some(l.block_record)
                    }
                    _ => None,
                })
                .map(Some)
                .ok_or_else(|| format!("entmake: no layout named {name:?}")),
            None => Ok(on_model.then(|| record("*Paper_Space")).flatten()),
        }
    })?
}

/// Adds `entity` in the space its owner names. The host puts what model space
/// owns on the current layout, as a copy of a drawn object is, unless asked.
pub(super) fn add(host: &mut dyn HostApi, entity: EntityType) -> Handle {
    if !in_model_space(host.document(), &entity) {
        return host.add_entity(entity);
    }
    match host.system_variable("CTAB") {
        Some(HostSettingValue::Text(tab)) if tab != "Model" => host
            .table_operation(TableOperation::BlockEntityAdd { block: "*Model_Space".into(), entity })
            .unwrap_or(Handle::NULL),
        _ => host.add_entity(entity),
    }
}

/// [`add`] for the entities of one command, in their order.
pub(super) fn add_all(host: &mut dyn HostApi, entities: Vec<EntityType>) -> Vec<Handle> {
    if !entities.iter().any(|entity| in_model_space(host.document(), entity)) {
        return host.add_entities(entities);
    }
    entities.into_iter().map(|entity| add(host, entity)).collect()
}

fn in_model_space(doc: &CadDocument, entity: &EntityType) -> bool {
    let owner = entity.common().owner_handle;
    !owner.is_null()
        && doc
            .block_records
            .iter()
            .any(|r| r.handle == owner && r.name.eq_ignore_ascii_case("*Model_Space"))
}

#[cfg(test)]
mod linetype_file_tests {
    use super::lin_definition;

    #[test]
    fn a_definition_is_found_by_its_name_in_any_case() {
        let source = "; own\n*GAS,Gas ---\nA,.5,-.2\n\n*HIDDEN2,x\n;;note\nA,.1,-.1\n*LAST,y";
        assert_eq!(lin_definition(source, "hidden2").as_deref(), Some("*HIDDEN2,x\nA,.1,-.1\n"));
        assert_eq!(lin_definition(source, "HIDDEN"), None);
        assert_eq!(lin_definition(source, "LAST"), None);
        assert!(lin_definition(super::LINETYPES, "HIDDEN").is_some());
    }
}
