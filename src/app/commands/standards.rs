//! `STANDARDS` and `CHECKSTANDARDS` (#6448): the standards files (`.dws`) of a
//! drawing, and how its layers, linetypes, text styles and dimension styles
//! differ from them.
//!
//! The list is kept where AutoCAD keeps it: the dictionary `AcStStandard` of
//! the named objects, one record for each file under the names `0`, `1`, ...,
//! with the path in group 1.

use super::*;
use crate::app::tool_form::{FormRead, ToolForm};
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::scene::clipboard::{kernel, ClipboardDeps};
use document::objects::{ObjectType, XRecord, XRecordEntry, XRecordValue};
use document::tables::{DimStyle, LineType, TextStyle};
use document::{Document, EntityType, Handle};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogEvent, DialogRow, DialogValue, HorizontalAlign};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DICTIONARY: &str = "AcStStandard";

/// The standards files the drawing names, in their order.
fn listed(document: &Document) -> Vec<String> {
    use crate::entities::annotative::as_dict;
    let Some(entries) = as_dict(document, document.header.named_objects_dict_handle)
        .and_then(|root| root.get(DICTIONARY))
        .and_then(|handle| as_dict(document, handle))
        .map(|list| list.entries.clone())
    else {
        return Vec::new();
    };
    let mut files: Vec<(usize, String)> = entries
        .iter()
        .filter_map(|(key, handle)| {
            let Some(ObjectType::XRecord(record)) = document.objects.get(handle) else { return None };
            let path = record.entries.iter().find_map(|entry| match &entry.value {
                XRecordValue::String(path) if entry.code == 1 => Some(path.clone()),
                _ => None,
            })?;
            Some((key.parse().unwrap_or(usize::MAX), path))
        })
        .collect();
    files.sort_by_key(|(key, _)| *key);
    files.into_iter().map(|(_, path)| path).collect()
}

fn write_list(document: &mut Document, files: &[String]) {
    use crate::entities::annotative::{as_dict, get_or_create_child_dict, root_named_dict_handle};
    let root = root_named_dict_handle(document);
    if files.is_empty() && as_dict(document, root).and_then(|root| root.get(DICTIONARY)).is_none() {
        return;
    }
    let list = get_or_create_child_dict(document, root, DICTIONARY);
    let old: Vec<Handle> =
        as_dict(document, list).map(|list| list.entries.iter().map(|(_, handle)| *handle).collect()).unwrap_or_default();
    for handle in old {
        document.objects.remove(&handle);
    }
    let records: Vec<(String, Handle)> = files
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let handle = document.allocate_handle();
            let mut record = XRecord::new();
            (record.handle, record.owner) = (handle, list);
            record.entries.push(XRecordEntry { code: 1, value: XRecordValue::String(path.clone()) });
            document.objects.insert(handle, ObjectType::XRecord(record));
            (index.to_string(), handle)
        })
        .collect();
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&list) {
        dictionary.entries = records;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Kind {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
}

const KINDS: [Kind; 4] = [Kind::Layer, Kind::Linetype, Kind::TextStyle, Kind::DimStyle];

impl Kind {
    fn label(self) -> String {
        match self {
            Kind::Layer => crate::t!("Layer"),
            Kind::Linetype => crate::t!("Linetype"),
            Kind::TextStyle => crate::t!("Text style"),
            Kind::DimStyle => crate::t!("Dimension style"),
        }
        .into_owned()
    }

    fn names(self, document: &Document) -> Vec<String> {
        let own = |name: &&str| !name.contains('|');
        match self {
            Kind::Layer => {
                document.layers.names().filter(own).filter(|n| !n.eq_ignore_ascii_case("Defpoints")).map(String::from).collect()
            }
            Kind::Linetype => document
                .line_types
                .names()
                .filter(own)
                .filter(|n| !["bylayer", "byblock", "continuous"].contains(&n.to_ascii_lowercase().as_str()))
                .map(String::from)
                .collect(),
            // A style without a name holds the shape file of a linetype.
            Kind::TextStyle => document
                .text_styles
                .iter()
                .filter(|style| !style.is_shape_file && !style.name.is_empty() && own(&style.name.as_str()))
                .map(|style| style.name.clone())
                .collect(),
            Kind::DimStyle => {
                document.dim_styles.names().filter(own).filter(|n| !n.contains('$')).map(String::from).collect()
            }
        }
    }

    fn has(self, document: &Document, name: &str) -> bool {
        match self {
            Kind::Layer => document.layers.contains(name),
            Kind::Linetype => document.line_types.contains(name),
            Kind::TextStyle => document.text_styles.contains(name),
            Kind::DimStyle => document.dim_styles.contains(name),
        }
    }
}

/// One property that is not as the standard has it.
#[derive(Clone, Debug, PartialEq)]
struct Difference {
    property: String,
    here: String,
    standard: String,
}

#[derive(Clone, Debug)]
pub(in crate::app) struct Problem {
    kind: Kind,
    name: String,
    /// The file that has the name; `None` when none has it.
    file: Option<usize>,
    differences: Vec<Difference>,
}

impl Problem {
    fn line(&self) -> String {
        let kind = self.kind.label();
        let name = &self.name;
        if self.file.is_none() {
            return crate::tf!("{kind} {name}: not in the standard").into_owned();
        }
        let all: Vec<String> =
            self.differences.iter().map(|d| format!("{} {} → {}", d.property, d.here, d.standard)).collect();
        format!("{kind} {name}: {}", all.join(", "))
    }
}

#[derive(Default)]
pub(in crate::app) struct StandardsState {
    /// The files of the open list, not yet written to the drawing.
    listed: Vec<String>,
    files: Vec<(String, Arc<Document>)>,
    problems: Vec<Problem>,
}

fn different(list: &mut Vec<Difference>, property: std::borrow::Cow<'static, str>, here: String, standard: String) {
    if here != standard {
        list.push(Difference { property: property.into_owned(), here, standard });
    }
}

fn linetype_text(line: &LineType) -> String {
    let parts: Vec<String> = line
        .elements
        .iter()
        .map(|element| match &element.complex {
            Some(complex) => {
                let what = complex.text().map(String::from).or_else(|| complex.shape_number().map(|n| format!("#{n}")));
                format!("{:.6}[{}]", element.length, what.unwrap_or_default())
            }
            None => format!("{:.6}", element.length),
        })
        .collect();
    parts.join(" ")
}

/// The names behind the handles a dimension style keeps, by their variable.
fn dim_names(document: &Document, style: &DimStyle) -> Vec<(i16, String)> {
    let name = |handle: Handle| {
        let text = document.text_styles.iter().find(|s| s.handle == handle).map(|s| s.name.clone());
        let block = || document.block_records.iter().find(|b| b.handle == handle).map(|b| b.name.clone());
        let line = || document.line_types.iter().find(|l| l.handle == handle).map(|l| l.name.clone());
        text.or_else(block).or_else(line).unwrap_or_default()
    };
    crate::entities::dim_override::diff_pairs(&DimStyle::new("-"), style)
        .into_iter()
        .filter_map(|(code, value)| match value {
            document::xdata::XDataValue::Handle(handle) if !handle.is_null() => Some((code, name(handle).to_uppercase())),
            _ => None,
        })
        .collect()
}

fn dim_differences(here: (&Document, &DimStyle), standard: (&Document, &DimStyle)) -> Vec<Difference> {
    use crate::entities::dim_override as vars;
    use document::xdata::XDataValue;
    let mut found = Vec::new();
    let variable = |code: i16| {
        vars::variable_for_code(code)
            .map(|(name, _)| name)
            .or_else(|| vars::handle_variable(code))
            .map_or_else(|| code.to_string(), str::to_string)
    };
    let text = |value: &XDataValue| match value {
        XDataValue::Real(v) => format!("{v}"),
        XDataValue::Integer16(v) => v.to_string(),
        XDataValue::String(v) => v.clone(),
        other => format!("{other:?}"),
    };
    let back = vars::diff_pairs(standard.1, here.1);
    for (code, value) in vars::diff_pairs(here.1, standard.1) {
        // The jog angle is left out, as in the reference's own check.
        if matches!(value, XDataValue::Handle(_)) || code == vars::DIMJOGANG {
            continue;
        }
        let own = back.iter().find(|(other, _)| *other == code).map(|(_, value)| text(value)).unwrap_or_default();
        // The name of the text style is told by its handle below.
        if own.is_empty() && text(&value).is_empty() {
            continue;
        }
        found.push(Difference { property: variable(code), here: own, standard: text(&value) });
    }
    let (own, theirs) = (dim_names(here.0, here.1), dim_names(standard.0, standard.1));
    let codes: std::collections::BTreeSet<i16> = own.iter().chain(&theirs).map(|(code, _)| *code).collect();
    for code in codes {
        let of = |list: &[(i16, String)]| {
            list.iter().find(|(other, _)| *other == code).map_or_else(|| "-".to_string(), |(_, name)| name.clone())
        };
        different(&mut found, variable(code).into(), of(&own), of(&theirs));
    }
    found
}

fn differences(kind: Kind, name: &str, here: &Document, standard: &Document) -> Vec<Difference> {
    let mut found = Vec::new();
    match kind {
        Kind::Layer => {
            let (Some(a), Some(b)) = (here.layers.get(name), standard.layers.get(name)) else { return found };
            let color = |c| crate::ui::color_select::color_display_name(c);
            different(&mut found, crate::t!("Color"), color(a.color), color(b.color));
            different(&mut found, crate::t!("Linetype"), a.line_type.to_uppercase(), b.line_type.to_uppercase());
            different(&mut found, crate::t!("Lineweight"), format!("{:?}", a.line_weight), format!("{:?}", b.line_weight));
            let clear = |t: &document::types::Transparency| format!("{:.0}%", t.as_percent() * 100.0);
            different(&mut found, crate::t!("Transparency"), clear(&a.transparency), clear(&b.transparency));
            let plots = |on| if on { crate::t!("Yes") } else { crate::t!("No") }.into_owned();
            different(&mut found, crate::t!("Plot"), plots(a.is_plottable), plots(b.is_plottable));
        }
        Kind::Linetype => {
            let (Some(a), Some(b)) = (here.line_types.get(name), standard.line_types.get(name)) else { return found };
            different(&mut found, crate::t!("Pattern"), linetype_text(a), linetype_text(b));
        }
        Kind::TextStyle => {
            let (Some(a), Some(b)) = (here.text_styles.get(name), standard.text_styles.get(name)) else { return found };
            // Neither the case of the name nor the height typed last matter,
            // and each drawing has handles of its own.
            let mut b: TextStyle = b.clone();
            (b.name, b.last_height, b.handle) = (a.name.clone(), a.last_height, a.handle);
            for change in crate::app::text_style_users::property_changes(a, &b) {
                found.push(Difference { property: change.property.label(), here: change.from, standard: change.to });
            }
        }
        Kind::DimStyle => {
            if let (Some(a), Some(b)) = (here.dim_styles.get(name), standard.dim_styles.get(name)) {
                found = dim_differences((here, a), (standard, b));
            }
        }
    }
    found
}

/// Everything in the drawing that is not as the files have it. The first file
/// that has a name decides.
fn check(document: &Document, files: &[(String, Arc<Document>)]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for kind in KINDS {
        let mut names = kind.names(document);
        names.sort_by_key(|name| name.to_lowercase());
        for name in names {
            let file = files.iter().position(|(_, file)| kind.has(file, &name));
            let differences = file.map(|file| differences(kind, &name, document, &files[file].1)).unwrap_or_default();
            if file.is_none() || !differences.is_empty() {
                problems.push(Problem { kind, name, file, differences });
            }
        }
    }
    problems
}

/// An object that uses the record: what a paste of it would bring along.
fn user_of(kind: Kind, name: &str) -> EntityType {
    let name = name.to_string();
    match kind {
        Kind::Layer | Kind::Linetype => {
            let mut line = document::entities::Line::from_points(Default::default(), Default::default());
            match kind {
                Kind::Layer => line.common.layer = name,
                _ => line.common.linetype = name,
            }
            EntityType::Line(line)
        }
        Kind::TextStyle => {
            let mut text = document::entities::Text::with_value("x", Default::default());
            text.style = name;
            EntityType::Text(Box::new(text))
        }
        Kind::DimStyle => {
            let linear = document::entities::DimensionLinear::new(Default::default(), Default::default());
            let mut dimension = document::entities::Dimension::Linear(linear);
            dimension.base_mut().style_name = name;
            EntityType::Dimension(Box::new(dimension))
        }
    }
}

/// Bring the record into the drawing with all it needs, when it is not there.
fn bring(document: &mut Document, kind: Kind, name: &str, standard: &Document) {
    if !kind.has(document, name) {
        kernel::merge_named_content(document, &ClipboardDeps::capture(standard, &[user_of(kind, name)]));
    }
}

/// Give the drawing's own record the properties the standard has. It keeps its
/// handle and its name, and a layer whether it is on, frozen or locked.
fn adopt(document: &mut Document, kind: Kind, name: &str, standard: &Document) -> bool {
    macro_rules! swap {
        ($table:ident, |$old:ident, $new:ident| $($keep:expr)?) => {{
            let Some($old) = document.$table.remove(name) else { return false };
            bring(document, kind, name, standard);
            let Some(mut $new) = document.$table.remove(name) else {
                document.$table.add_or_replace($old);
                return false;
            };
            $new.handle = $old.handle;
            $new.name = $old.name.clone();
            $($keep;)?
            document.$table.add_or_replace($new);
            true
        }};
    }
    match kind {
        Kind::Layer => swap!(layers, |old, new| {
            new.flags = old.flags;
            new.xref_block_record_handle = old.xref_block_record_handle;
        }),
        Kind::Linetype => swap!(line_types, |old, new|),
        Kind::TextStyle => swap!(text_styles, |old, new| new.last_height = old.last_height),
        Kind::DimStyle => swap!(dim_styles, |old, new|),
    }
}

/// Whether `entity` was changed: every place that names `old` names `new`.
fn retarget(entity: &mut EntityType, kind: Kind, old: &str, new: &str, handles: (Handle, Handle)) -> bool {
    let mut hit = false;
    let mut put = |slot: &mut String| {
        if slot.eq_ignore_ascii_case(old) {
            *slot = new.to_string();
            hit = true;
        }
    };
    let of_common = |common: &mut document::entities::EntityCommon, put: &mut dyn FnMut(&mut String)| match kind {
        Kind::Layer if common.layer.eq_ignore_ascii_case(old) => {
            put(&mut common.layer);
            common.layer_handle = None;
        }
        Kind::Linetype if common.linetype.eq_ignore_ascii_case(old) => {
            put(&mut common.linetype);
            common.linetype_handle = None;
        }
        _ => {}
    };
    of_common(entity.common_mut(), &mut put);
    if let EntityType::Insert(insert) = entity {
        for attribute in &mut insert.attributes {
            of_common(&mut attribute.common, &mut put);
            if kind == Kind::TextStyle {
                put(&mut attribute.text_style);
            }
        }
    }
    match (kind, &mut *entity) {
        (Kind::TextStyle, EntityType::Text(text)) => put(&mut text.style),
        (Kind::TextStyle, EntityType::MText(text)) => put(&mut text.style),
        (Kind::TextStyle, EntityType::AttributeDefinition(definition)) => put(&mut definition.text_style),
        (Kind::TextStyle, EntityType::MultiLeader(leader)) => {
            for slot in [&mut leader.text_style_handle, &mut leader.context.text_style_handle] {
                if *slot == Some(handles.0) {
                    *slot = Some(handles.1);
                    hit = true;
                }
            }
        }
        (Kind::DimStyle, EntityType::Dimension(dimension)) => put(&mut dimension.base_mut().style_name),
        (Kind::DimStyle, EntityType::Leader(leader)) => put(&mut leader.dimension_style),
        (Kind::DimStyle, EntityType::Tolerance(tolerance)) => put(&mut tolerance.dimension_style_name),
        _ => {}
    }
    hit
}

/// Everything that uses `old` uses `new` of the standard, and `old` goes.
/// The objects changed, or why not.
fn replace(scene: &mut crate::scene::Scene, kind: Kind, old: &str, new: &str, standard: &Document) -> Result<Vec<Handle>, String> {
    if kind == Kind::Layer && old == "0" || kind != Kind::Layer && kind != Kind::Linetype && old.eq_ignore_ascii_case("Standard") {
        return Err(crate::tf!("{old} cannot be replaced").into_owned());
    }
    let document = &mut scene.session.document;
    bring(document, kind, new, standard);
    let handle = |document: &Document, name: &str| match kind {
        Kind::Layer => document.layers.get(name).map(|r| r.handle),
        Kind::Linetype => document.line_types.get(name).map(|r| r.handle),
        Kind::TextStyle => document.text_styles.get(name).map(|r| r.handle),
        Kind::DimStyle => document.dim_styles.get(name).map(|r| r.handle),
    };
    let (Some(from), Some(to)) = (handle(document, old), handle(document, new)) else {
        return Err(crate::tf!("{new} could not be read from the standard").into_owned());
    };
    let changed: Vec<EntityType> = document
        .entities()
        .filter_map(|entity| {
            let mut entity = entity.clone();
            retarget(&mut entity, kind, old, new, (from, to)).then_some(entity)
        })
        .collect();
    let handles: Vec<Handle> = changed.iter().map(|entity| entity.common().handle).collect();
    for entity in changed {
        if let Some(slot) = document.get_entity_mut(entity.common().handle) {
            *slot = entity;
        }
    }
    let put = |slot: &mut String| {
        if slot.eq_ignore_ascii_case(old) {
            *slot = new.to_string();
        }
    };
    match kind {
        Kind::Layer => {
            put(&mut document.header.current_layer_name);
            document.layers.remove(old);
        }
        Kind::Linetype => {
            crate::scene::linetype_service::rename_table_references(document, old, new);
            for style in document.dim_styles.iter_mut() {
                for slot in [&mut style.dimltex_handle, &mut style.dimltex1_handle, &mut style.dimltex2_handle] {
                    if *slot == from {
                        *slot = to;
                    }
                }
            }
            document.line_types.remove(old);
        }
        Kind::TextStyle => {
            put(&mut document.header.current_text_style_name);
            for style in document.dim_styles.iter_mut() {
                put(&mut style.dimtxsty);
                if style.dimtxsty_handle == from {
                    style.dimtxsty_handle = to;
                }
            }
            for object in document.objects.values_mut() {
                match object {
                    ObjectType::MultiLeaderStyle(style) if style.text_style_handle == Some(from) => {
                        style.text_style_handle = Some(to);
                    }
                    ObjectType::TableStyle(style) => {
                        for row in [&mut style.data_row_style, &mut style.header_row_style, &mut style.title_row_style] {
                            if row.text_style_handle == Some(from) {
                                row.text_style_handle = Some(to);
                            }
                            put(&mut row.text_style_name);
                        }
                    }
                    _ => {}
                }
            }
            document.text_styles.remove(old);
        }
        Kind::DimStyle => {
            put(&mut document.header.current_dimstyle_name);
            document.dim_styles.remove(old);
        }
    }
    Ok(handles)
}

impl OpenCADStudio {
    /// The file a name in the list stands for: as it is, or beside the drawing.
    fn standards_path(&self, i: usize, name: &str) -> PathBuf {
        let path = PathBuf::from(name);
        // The list comes from the drawing: a server is asked only when allowed.
        let there = |path: &Path| crate::servers::allowed(&path.to_string_lossy()) && path.exists();
        let beside = || {
            let folder = self.tabs[i].current_path.as_ref()?.parent()?;
            // A path of another computer: its last part, with either slash.
            let file = name.rsplit(['/', '\\']).next()?;
            [folder.join(name), folder.join(file)].into_iter().find(|path| there(path))
        };
        if path.is_absolute() && there(&path) { path } else { beside().unwrap_or(path) }
    }

    fn read_standards(&mut self, i: usize) -> Vec<(String, Arc<Document>)> {
        let mut read = Vec::new();
        for name in listed(&self.tabs[i].scene.session.document) {
            let path = self.standards_path(i, &name);
            #[cfg(not(target_arch = "wasm32"))]
            let file = if crate::servers::allowed(&path.to_string_lossy()) {
                crate::io::load_file(&path)
            } else {
                Err(crate::t!("the server is not allowed").into_owned())
            };
            #[cfg(target_arch = "wasm32")]
            let file: Result<Document, String> =
                Err(crate::t!("Standards files cannot be read in the web app.").into_owned());
            match file {
                Ok(file) => read.push((name, Arc::new(file))),
                Err(error) => {
                    let name = path.display();
                    self.command_line.push_error(crate::tf!("Standards file {name}: {error}").as_ref());
                }
            }
        }
        read
    }

    fn set_standards(&mut self, i: usize, files: &[String]) {
        if listed(&self.tabs[i].scene.session.document) == files {
            return;
        }
        self.push_undo_snapshot(i, "STANDARDS");
        write_list(&mut self.tabs[i].scene.session.document, files);
        self.tabs[i].dirty = true;
        let count = files.len();
        self.command_line.push_output(crate::tf!("STANDARDS: {count} file(s) attached").as_ref());
    }

    fn open_standards_window(&mut self, i: usize) {
        self.dialogs.standards.listed = listed(&self.tabs[i].scene.session.document);
        let mut def = DialogDef::new(crate::t!("Drawing Standards"))
            .with_control(DialogControl::InfoText {
                text: crate::t!("The drawing is checked against these files. For a name in more than one of them the first decides.").into_owned(),
                align_h: None,
            })
            .with_control(DialogControl::ListBox {
                id: "files".into(),
                label: String::new(),
                options: self.dialogs.standards.listed.clone(),
                default_selected: Vec::new(),
                multi_select: true,
                height: Some(160.0),
            })
            .with_row(DialogRow::new(vec![button("add", "Add Files..."), button("remove", "Remove"), button("check", "Check Standards...")]));
        def.submit_label = crate::t!("OK").into_owned();
        def.width = Some(620.0);
        self.open_tool_form(
            def,
            ToolForm {
                event: standards_event,
                accept: |app, _| {
                    let files = std::mem::take(&mut app.dialogs.standards.listed);
                    app.set_standards(app.active_tab, &files);
                    Task::none()
                },
            },
        );
    }

    fn start_check(&mut self, i: usize) -> bool {
        if listed(&self.tabs[i].scene.session.document).is_empty() {
            self.command_line
                .push_error(crate::t!("No standards file is attached. Attach one with STANDARDS.").as_ref());
            return false;
        }
        let files = self.read_standards(i);
        if files.is_empty() {
            return false;
        }
        self.finish_all_pending_history();
        self.dialogs.standards.problems = check(&self.tabs[i].scene.session.document, &files);
        self.dialogs.standards.files = files;
        true
    }

    /// The names the standard has for the kind of the problem.
    fn standard_names(&self, problem: &Problem) -> Vec<String> {
        let files = &self.dialogs.standards.files;
        match problem.file {
            Some(_) => vec![problem.name.clone()],
            None => {
                let mut names: Vec<String> = files.iter().flat_map(|(_, file)| problem.kind.names(file)).collect();
                names.sort_by_key(|name| name.to_lowercase());
                names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                names
            }
        }
    }

    /// Fix the problems at `which`, those without the name in the standard
    /// with `with`. One undo step. Returns how many were fixed.
    fn fix_standards(&mut self, i: usize, which: &[usize], with: Option<&str>) -> usize {
        let files = self.dialogs.standards.files.clone();
        let problems: Vec<Problem> =
            which.iter().filter_map(|index| self.dialogs.standards.problems.get(*index).cloned()).collect();
        let mut fixed = Vec::new();
        self.push_undo_snapshot(i, "CHECKSTANDARDS");
        for problem in &problems {
            let done = match (problem.file, with) {
                (Some(file), _) => adopt(
                    &mut self.tabs[i].scene.session.document,
                    problem.kind,
                    &problem.name,
                    &files[file].1,
                )
                .then_some(())
                .ok_or_else(|| crate::tf!("{} could not be read from the standard", problem.name).into_owned()),
                (None, Some(with)) => match files.iter().find(|(_, file)| problem.kind.has(file, with)) {
                    Some((_, file)) => {
                        let scene = &mut self.tabs[i].scene;
                        replace(scene, problem.kind, &problem.name, with, file).map(|_| {
                            if problem.kind == Kind::Layer && self.tabs[i].active_layer.eq_ignore_ascii_case(&problem.name) {
                                self.tabs[i].active_layer = with.to_string();
                            }
                        })
                    }
                    None => Err(crate::tf!("{with} is not in the standard").into_owned()),
                },
                (None, None) => continue,
            };
            match done {
                Ok(()) => fixed.push((problem.kind, problem.name.clone())),
                Err(error) => self.command_line.push_error(crate::tf!("CHECKSTANDARDS: {error}").as_ref()),
            }
        }
        if !fixed.is_empty() {
            self.tabs[i].dirty = true;
            let scene = &mut self.tabs[i].scene;
            scene.invalidate_dependency_index();
            scene.bump_geometry();
            self.sync_ribbon_layers();
            self.refresh_properties();
        }
        self.dialogs
            .standards
            .problems
            .retain(|problem| !fixed.iter().any(|(kind, name)| *kind == problem.kind && *name == problem.name));
        fixed.len()
    }

    fn report_standards(&mut self) {
        let lines: Vec<String> = self.dialogs.standards.problems.iter().map(Problem::line).collect();
        let count = lines.len();
        for line in &lines {
            self.command_line.push_output(line);
        }
        self.command_line.push_output(crate::tf!("CHECKSTANDARDS: {count} difference(s) from the standard").as_ref());
    }

    fn open_check_window(&mut self) {
        let mut def = DialogDef::new(crate::t!("Check Standards"))
            .with_control(DialogControl::Label { id: "count".into(), text: String::new(), align_h: Some(HorizontalAlign::Left) })
            .with_control(DialogControl::ListBox {
                id: "problems".into(),
                label: String::new(),
                options: Vec::new(),
                default_selected: vec![0],
                multi_select: false,
                height: Some(200.0),
            })
            .with_control(DialogControl::Table {
                id: "differences".into(),
                label: None,
                headers: ["Property", "Drawing", "Standard"].map(|head| crate::i18n::translate(head).into_owned()).to_vec(),
                rows: Vec::new(),
                allow_add: false,
                allow_delete: false,
            })
            .with_control(DialogControl::Choice {
                id: "with".into(),
                label: crate::t!("Replace with").into_owned(),
                options: Vec::new(),
                default_index: 0,
            })
            .with_row(DialogRow::new(vec![button("fix", "Fix"), button("fix_kind", "Fix All of This Kind"), button("skip", "Skip")]));
        def.submit_label = crate::t!("Close").into_owned();
        def.width = Some(680.0);
        self.open_tool_form(
            def,
            ToolForm {
                event: check_event,
                accept: |app, _| {
                    app.dialogs.standards = StandardsState::default();
                    Task::none()
                },
            },
        );
        self.show_problem(0, true);
    }

    /// The problem at `index` in the window, with the list again after a change.
    fn show_problem(&mut self, index: usize, list: bool) {
        let problems = &self.dialogs.standards.problems;
        let index = index.min(problems.len().saturating_sub(1));
        let count = problems.len();
        let mut values = vec![(
            "count".to_string(),
            DialogValue::Text(if count == 0 {
                crate::t!("The drawing agrees with the standard.").into_owned()
            } else {
                crate::tf!("{count} difference(s) from the standard").into_owned()
            }),
        )];
        if list {
            let options = problems
                .iter()
                .map(|problem| match problem.file {
                    Some(_) => format!("{}  {}", problem.kind.label(), problem.name),
                    None => format!("{}  {}   ({})", problem.kind.label(), problem.name, crate::t!("not in the standard")),
                })
                .collect();
            values.push(("problems".into(), DialogValue::ChoiceOptions { options, selected_index: index }));
        }
        let problem = problems.get(index).cloned();
        let names = problem.as_ref().map(|problem| self.standard_names(problem)).unwrap_or_default();
        let rows = problem
            .iter()
            .flat_map(|problem| &problem.differences)
            .map(|d| vec![d.property.clone(), d.here.clone(), d.standard.clone()])
            .collect();
        values.push(("differences".into(), DialogValue::Table(rows)));
        values.push(("with".into(), DialogValue::ChoiceOptions { options: names, selected_index: 0 }));
        for id in ["fix", "fix_kind", "skip"] {
            values.push((id.into(), DialogValue::Enabled(problem.is_some())));
        }
        self.set_form_values(values);
    }
}

fn button(id: &str, label: &str) -> DialogControl {
    DialogControl::Button {
        id: id.into(),
        label: crate::i18n::translate(label).into_owned(),
        action: None,
        align_h: None,
        width: None,
    }
}

fn standards_event(app: &mut OpenCADStudio, event: &DialogEvent) -> Task<Message> {
    match event.control_id.as_str() {
        "add" => Task::perform(
            async {
                let picked = crate::sys::file_dialog()
                    .add_filter(crate::t!("Standards files").as_ref(), &["dws", "DWS"])
                    .add_filter(crate::t!("CAD Files").as_ref(), &["dws", "dwg", "dwt", "DWS", "DWG", "DWT"])
                    .pick_files()
                    .await?;
                Some(picked.iter().map(crate::sys::handle_path).collect::<Vec<_>>())
            },
            |picked: Option<Vec<PathBuf>>| match picked {
                Some(files) => Message::Command(format!("STANDARDSADD {}", serde_json::json!(files))),
                None => Message::Noop,
            },
        ),
        "remove" => {
            let rows = event.current_values.rows("files");
            let mut at = 0;
            app.dialogs.standards.listed.retain(|_| {
                at += 1;
                !rows.contains(&(at - 1))
            });
            app.refresh_standards_list();
            Task::none()
        }
        "check" => {
            let files = std::mem::take(&mut app.dialogs.standards.listed);
            let i = app.active_tab;
            app.close_active_modal();
            app.set_standards(i, &files);
            Task::done(Message::Command("CHECKSTANDARDS".into()))
        }
        _ => Task::none(),
    }
}

impl OpenCADStudio {
    fn refresh_standards_list(&mut self) {
        let options = self.dialogs.standards.listed.clone();
        self.set_form_values([("files".to_string(), DialogValue::ChoiceOptions { options, selected_index: 0 })]);
        // Nothing stays picked in it.
        self.set_form_values([(
            "files".to_string(),
            DialogValue::MultiChoice { indices: Vec::new(), texts: Vec::new() },
        )]);
    }
}

fn check_event(app: &mut OpenCADStudio, event: &DialogEvent) -> Task<Message> {
    let i = app.active_tab;
    let index = event.current_values.rows("problems").first().copied().unwrap_or(0);
    let with = event.current_values.text("with");
    match event.control_id.as_str() {
        "problems" => app.show_problem(index, false),
        "fix" => {
            app.fix_standards(i, &[index], Some(&with));
            app.show_problem(index, true);
        }
        "fix_kind" => {
            let problems = &app.dialogs.standards.problems;
            let Some(chosen) = problems.get(index).cloned() else { return Task::none() };
            // All that differ in a property, or all without the name.
            let same = |problem: &Problem| problem.kind == chosen.kind && problem.file.is_some() == chosen.file.is_some();
            let which: Vec<usize> = (0..problems.len()).filter(|&at| same(&problems[at])).collect();
            app.fix_standards(i, &which, Some(&with));
            app.show_problem(index, true);
        }
        "skip" => {
            if index < app.dialogs.standards.problems.len() {
                app.dialogs.standards.problems.remove(index);
            }
            app.show_problem(index, true);
        }
        _ => {}
    }
    Task::none()
}

fn start_standards(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.open_standards_window(i);
    Some(app.finish_dispatch(command_text))
}

fn start_standards_add(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let files = command_text.split_once(' ').and_then(|(_, rest)| serde_json::from_str::<Vec<String>>(rest).ok());
    let Some(files) = files else { return Some(Task::none()) };
    for file in files {
        crate::servers::allow_chosen(Path::new(&file));
        if !app.dialogs.standards.listed.iter().any(|known| known.eq_ignore_ascii_case(&file)) {
            app.dialogs.standards.listed.push(file);
        }
    }
    app.refresh_standards_list();
    Some(Task::none())
}

fn standards_flow() -> PromptFlow {
    Box::new(|answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = (|| {
            let what = q.keyword(
                crate::t!("-STANDARDS  Enter an option [?/Attach/Detach] <?>:").into_owned(),
                Some("LIST"),
                &[("?", "LIST"), ("Attach", "ATTACH"), ("Detach", "DETACH")],
            )?;
            let file = match what {
                "ATTACH" => q.text(crate::t!("-STANDARDS  Enter name of standards file:").into_owned(), None)?,
                "DETACH" => q.text(crate::t!("-STANDARDS  Enter name of file to detach, or *:").into_owned(), None)?,
                _ => String::new(),
            };
            Ok(PromptStep::Run(format!("-STANDARDS {}", serde_json::json!([what, file.trim().trim_matches('"')]))))
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_standards(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some((_, rest)) = command_text.split_once(' ') else {
        let command = ScriptPromptCommand::new("-STANDARDS", standards_flow()).raw_from(1);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(app.finish_dispatch(command_text));
    };
    let Ok((what, file)) = serde_json::from_str::<(String, String)>(rest) else {
        app.command_line.push_error(crate::t!("Invalid input.").as_ref());
        return Some(app.finish_dispatch(command_text));
    };
    let mut files = listed(&app.tabs[i].scene.session.document);
    match what.as_str() {
        "ATTACH" => {
            crate::servers::allow_chosen(Path::new(&file));
            let path = app.standards_path(i, &file);
            if !path.is_file() {
                app.command_line.push_error(crate::t!("No such file or folder.").as_ref());
            } else {
                crate::servers::allow_chosen(&path);
                let path = std::path::absolute(&path).unwrap_or(path).to_string_lossy().into_owned();
                if !files.contains(&path) {
                    files.push(path);
                }
                app.set_standards(i, &files);
            }
        }
        "DETACH" => {
            let count = files.len();
            let same = |known: &String| {
                file == "*"
                    || known.eq_ignore_ascii_case(&file)
                    || known.rsplit(['/', '\\']).next().is_some_and(|name| name.eq_ignore_ascii_case(&file))
            };
            files.retain(|known| !same(known));
            if files.len() == count {
                app.command_line.push_error(crate::tf!("{file} is not attached").as_ref());
            }
            app.set_standards(i, &files);
        }
        _ => {
            for file in &files {
                app.command_line.push_output(file);
            }
            let count = files.len();
            app.command_line.push_output(crate::tf!("STANDARDS: {count} file(s) attached").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

fn start_check_standards(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.start_check(i) {
        if app.lifecycle.headless || app.script_answers() {
            app.report_standards();
        } else {
            app.open_check_window();
        }
    }
    Some(app.finish_dispatch(command_text))
}

fn check_flow() -> PromptFlow {
    Box::new(|answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = q
            .keyword(
                crate::t!("-CHECKSTANDARDS  Enter an option [Report/Fix] <Report>:").into_owned(),
                Some("REPORT"),
                &[("Report", "REPORT"), ("Fix", "FIX")],
            )
            .map(|what| PromptStep::Run(format!("-CHECKSTANDARDS {what}")));
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_check(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some((_, what)) = command_text.split_once(' ') else {
        let command = ScriptPromptCommand::new("-CHECKSTANDARDS", check_flow());
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(app.finish_dispatch(command_text));
    };
    if app.start_check(i) {
        if "FIX".starts_with(what.trim().to_ascii_uppercase().as_str()) {
            let all: Vec<usize> = (0..app.dialogs.standards.problems.len()).collect();
            let count = app.fix_standards(i, &all, None);
            app.command_line.push_output(crate::tf!("CHECKSTANDARDS: {count} fixed").as_ref());
        }
        app.report_standards();
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["STANDARDS"], start_standards));
inventory::submit!(crate::app::commands::AppCommandStart::internal(&["STANDARDSADD"], start_standards_add));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "STANDARDSADD ", start: start_standards_add });
inventory::submit!(crate::app::commands::AppCommandStart::new(&["-STANDARDS"], start_dash_standards));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "-STANDARDS ", start: start_dash_standards });
inventory::submit!(crate::app::commands::AppCommandStart::new(&["CHECKSTANDARDS"], start_check_standards));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["-CHECKSTANDARDS"], start_dash_check));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "-CHECKSTANDARDS ", start: start_dash_check });

#[cfg(test)]
mod tests {
    use super::*;
    use document::types::Color;

    fn app() -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        (app, i)
    }

    fn layer(document: &mut Document, name: &str, color: u8) {
        let mut layer = document::tables::Layer::new(name);
        layer.handle = document.allocate_handle();
        layer.color = Color::Index(color);
        document.layers.add_or_replace(layer);
    }

    /// The list goes through a DWG; what differs is found, fixed, and gone.
    #[test]
    fn a_drawing_is_checked_and_fixed() {
        let folder = std::env::temp_dir().join(format!("ocs-standards-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("office.dws");
        let (standard, s) = app();
        let mut standard = standard.tabs[s].scene.session.document.clone();
        layer(&mut standard, "Walls", 1);
        layer(&mut standard, "Doors", 3);
        if let Some(style) = standard.dim_styles.get_mut("Standard") {
            style.dimasz = 7.5;
        }
        if let Some(style) = standard.text_styles.get_mut("Standard") {
            style.width_factor = 0.8;
        }
        crate::io::save(&standard, &file).expect("the standard");

        let (mut app, i) = app();
        let document = &mut app.tabs[i].scene.session.document;
        layer(document, "Walls", 5);
        layer(document, "Door", 4);
        let walls = document.layers.get("Walls").unwrap().handle;
        document.layers.get_mut("Walls").unwrap().flags.frozen = true;
        let mut line = document::entities::Line::from_points(Default::default(), document::types::Vector3::new(5.0, 0.0, 0.0));
        line.common.layer = "Door".into();
        let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
        app.set_standards(i, &[file.to_string_lossy().into_owned()]);
        let drawing = folder.join("drawing.dwg");
        crate::io::save(&app.tabs[i].scene.session.document, &drawing).expect("the drawing");
        let read = crate::io::load_file(&drawing).expect("read again");
        assert_eq!(listed(&read), [file.to_string_lossy()]);

        assert!(app.start_check(i));
        let found = |app: &OpenCADStudio, kind: Kind, name: &str| {
            app.dialogs.standards.problems.iter().position(|p| p.kind == kind && p.name == name)
        };
        let lines: Vec<String> = app.dialogs.standards.problems.iter().map(Problem::line).collect();
        for (kind, name) in
            [(Kind::Layer, "Walls"), (Kind::Layer, "Door"), (Kind::TextStyle, "Standard"), (Kind::DimStyle, "Standard")]
        {
            assert!(found(&app, kind, name).is_some(), "{name}: {lines:?}");
        }
        let door = found(&app, Kind::Layer, "Door").unwrap();
        app.fix_standards(i, &[door], Some("Doors"));
        let all: Vec<usize> = (0..app.dialogs.standards.problems.len()).collect();
        app.fix_standards(i, &all, None);
        let document = &app.tabs[i].scene.session.document;
        assert_eq!(document.get_entity(line).unwrap().common().layer, "Doors");
        assert!(document.layers.get("Door").is_none());
        let fixed = document.layers.get("Walls").unwrap();
        assert_eq!((fixed.color, fixed.handle, fixed.flags.frozen), (Color::Index(1), walls, true));
        assert_eq!(document.dim_styles.get("Standard").unwrap().dimasz, 7.5);
        assert_eq!(document.text_styles.get("Standard").unwrap().width_factor, 0.8);
        assert!(app.start_check(i));
        let left: Vec<String> = app.dialogs.standards.problems.iter().map(Problem::line).collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Handles of their own make no difference, the linked variables have
    /// their names, and a standard without linetypes allows none (#6478).
    #[test]
    fn only_what_differs_is_listed() {
        let (app, i) = app();
        let mut standard = app.tabs[i].scene.session.document.clone();
        let mut drawing = standard.clone();
        drawing.allocate_handle();
        for document in [&mut standard, &mut drawing] {
            let mut style = TextStyle::new("NOTES");
            style.handle = document.allocate_handle();
            style.font_file = "arial.ttf".into();
            document.text_styles.add(style).unwrap();
        }
        let files = |standard: Document| [("office.dws".to_string(), Arc::new(standard))];
        let lines = |drawing: &Document, standard: Document| -> Vec<String> {
            check(drawing, &files(standard)).iter().map(Problem::line).collect()
        };
        assert_eq!(lines(&drawing, standard.clone()), [""; 0]);
        for name in ["ISO-25", "Annotative"] {
            let style = drawing.dim_styles.get(name).unwrap();
            assert_eq!((style.dimtolj, style.dimjogang), (0, std::f64::consts::FRAC_PI_4));
            assert_eq!(style.dimtxsty_handle, drawing.text_styles.get("Standard").unwrap().handle);
        }

        let notes = drawing.text_styles.get("NOTES").unwrap().handle;
        drawing.dim_styles.get_mut("ISO-25").unwrap().dimtxsty_handle = notes;
        let found = lines(&drawing, standard.clone());
        assert!(found.len() == 1 && found[0].contains("DIMTXSTY NOTES → STANDARD"), "{found:?}");

        let own = Kind::Linetype.names(&standard);
        assert!(!own.is_empty());
        for name in &own {
            standard.line_types.remove(name);
        }
        let found = check(&drawing, &files(standard));
        assert_eq!(found.iter().filter(|problem| problem.kind == Kind::Linetype).count(), own.len());
    }
}
