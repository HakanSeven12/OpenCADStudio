//! PROCESSLINEWORK: coded COGO points joined into lines by a code table, as
//! one undo step (#4434). The rules are in `modules::civil::linework`; this
//! reads the points and writes the lines: 3D polylines, survey figures of
//! the drawing's survey database, or feature lines on a site.
//!
//! - `PROCESSLINEWORK` runs on the selected COGO points, or asks for a
//!   point group (or another code table).
//! - `PROCESSLINEWORK GROUP <name>` runs on a point group (`_All Points`
//!   when the name is empty).
//! - `PROCESSLINEWORK TABLE <file>` sets the code table, remembered in the
//!   user settings. Without one the example table that ships with the
//!   application is used.
//! - `PROCESSLINEWORK OUTPUT <Polylines|Figures|Featurelines>` sets what
//!   the lines are written as, remembered in the user settings (3D
//!   polylines until then). Survey figures need the drawing's survey
//!   database and stop when it has none; a line a survey figure or feature
//!   line cannot be is drawn as a 3D polyline, with a warning at its first
//!   point.
//!
//! The code table's optional columns draw the codes (#4698): lines take
//! their code's linetype, linetype scale and colour; each shot left as a
//! point gets its code's symbol, a block inserted at the point on the
//! code's layer at the symbol size (paper millimetres) times the
//! annotation scale. A block or linetype the drawing lacks is copied from
//! the table's library drawing, as DesignCenter copies it; one the
//! library lacks too is left out with a warning.

use document::classes::aec::civil as c3d;
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::linework::{
    self, CodeTable, Colour, Figure, Line, Output, Shot, Style, Warning,
};

/// The example code table in `assets/`, used until the user picks one.
pub const EXAMPLE_TABLE: &str = include_str!("../../../assets/linework/linework_codes_example.csv");

const PROMPT: &str = "PROCESSLINEWORK  Points to process [Group/Table/Output] <Group>:";
const OUTPUT_PROMPT: &str = "Write the lines as [Polylines/Figures/Featurelines]:";

/// The code table the command uses: the user's file when one is set,
/// else the example. An unreadable or wrong file is an error.
fn code_table(path: Option<&str>) -> Result<(CodeTable, String), String> {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return CodeTable::parse(EXAMPLE_TABLE)
            .map(|t| (t, crate::t!("the example code table").into_owned()));
    };
    let bytes = std::fs::read(path)
        .map_err(|_| crate::tf!("Unable to read the code table: {}", path).into_owned())?;
    CodeTable::parse(&String::from_utf8_lossy(&bytes))
        .map(|t| (t, path.to_string()))
        .map_err(|e| crate::tf!("Code table {}: {}", path, e).into_owned())
}

/// The COGO point number of entity `e`, when it is one.
fn cogo_number(e: &EntityType) -> Option<u32> {
    match e {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => a.cogo_point_number(),
            _ => None,
        },
        _ => None,
    }
}

/// The drawing's COGO points whose numbers are in `numbers`, as shots in
/// import order (the order of the drawing's point database).
fn shots(doc: &document::Document, numbers: &[u32]) -> Vec<Shot> {
    let numbers: std::collections::HashSet<u32> = numbers.iter().copied().collect();
    c3d::cogo_points(doc)
        .into_iter()
        .enumerate()
        .filter(|(_, p)| numbers.contains(&p.number))
        .map(|(k, p)| Shot {
            number: p.number,
            at: [p.position.x, p.position.y, p.position.z],
            description: p.description,
            order: Some(k),
        })
        .collect()
}

/// The output's name in messages.
fn output_name(output: Output) -> String {
    match output {
        Output::Polylines => crate::t!("3D polylines"),
        Output::Figures => crate::t!("survey figures"),
        Output::FeatureLines => crate::t!("feature lines"),
    }
    .into_owned()
}

/// The names the drawing's records of class `dxf` already carry
/// (upper case): a new survey figure or feature line takes another.
fn taken_names(doc: &document::Document, dxf: &str) -> std::collections::HashSet<String> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == dxf => match dxf {
                    "AECC_FEATURE_LINE" => a.feature_line_name().map(|n| n.0),
                    _ => a.decode().strings.get(3).cloned(),
                },
                _ => None,
            },
            _ => None,
        })
        .filter(|n| !n.is_empty())
        .map(|n| n.to_uppercase())
        .collect()
}

/// `line` as a 3D polyline on its layer (arcs as chords).
fn add_polyline(scene: &mut crate::scene::Scene, line: &Line) -> Handle {
    let points = linework::densify(&line.vertices, line.closed, linework::ARC_STEP_DEG);
    let mut pl = document::entities::Polyline3D::from_points(
        points
            .iter()
            .map(|p| Vector3::new(p[0], p[1], p[2]))
            .collect(),
    );
    if line.closed {
        pl.close();
    }
    pl.common.layer = line.layer.clone();
    scene.add_entity(EntityType::Polyline3D(Box::new(pl)))
}

/// The survey figure `shape` named `name` in the drawing's survey database `db`, on `layer`
/// (layer 0 when `None`).
fn write_figure(
    doc: &mut document::Document,
    db: &super::super::civil::SurveyDatabase,
    name: &str,
    shape: &Figure,
    layer: Option<&str>,
) -> Result<Handle, document::error::DxfError> {
    match shape {
        Figure::Straight(pts) => {
            let pts: Vec<(f64, f64)> = pts.iter().map(|p| (p[0], p[1])).collect();
            c3d::add_survey_figure(
                doc, db.face, db.display, db.style, name, &db.site, &pts, layer,
            )
        }
        Figure::Curved(pis, bulge) => {
            let pis: Vec<(f64, f64)> = pis.iter().map(|p| (p[0], p[1])).collect();
            c3d::add_survey_figure_curved(
                doc, db.face, db.style, name, &db.site, &pis, *bulge, layer,
            )
            .map(|(h, _satellite)| h)
        }
    }
}

/// Entity `h` moved to `layer` (an existing layer).
fn put_on_layer(doc: &mut document::Document, h: Handle, layer: &str) {
    let layer_handle = doc.layers.get(layer).map(|l| l.handle);
    if let Some(EntityType::Extended(x)) = doc.get_entity_mut(h) {
        x.common.layer = layer.to_string();
        x.common.layer_handle = layer_handle;
    }
}

/// The drawing colour of a table colour.
fn colour(c: Colour) -> document::types::Color {
    use document::types::Color as C;
    match c {
        Colour::ByLayer => C::ByLayer,
        Colour::ByBlock => C::ByBlock,
        Colour::Index(n) => C::Index(n),
        Colour::Rgb(r, g, b) => C::Rgb { r, g, b },
    }
}

/// Linetypes every drawing has, never looked for in a library.
fn fixed_linetype(name: &str) -> bool {
    ["BYLAYER", "BYBLOCK", "CONTINUOUS"]
        .iter()
        .any(|f| name.eq_ignore_ascii_case(f))
}

/// The style of a line put on entity `h`: its linetype when the drawing
/// has it, its linetype scale and colour.
fn style_entity(doc: &mut document::Document, h: Handle, style: &Style) {
    let linetype = (!style.linetype.is_empty())
        .then(|| {
            if fixed_linetype(&style.linetype) {
                Some(style.linetype.clone())
            } else {
                doc.line_types.get(&style.linetype).map(|l| l.name.clone())
            }
        })
        .flatten();
    let Some(entity) = doc.get_entity_mut(h) else {
        return;
    };
    let common = entity.common_mut();
    if let Some(name) = linetype {
        common.linetype = name;
        common.linetype_handle = None;
    }
    if let Some(scale) = style.ltscale {
        common.linetype_scale = scale;
    }
    if let Some(c) = style.colour {
        common.color = colour(c);
    }
}

/// A block (`true`) or linetype the drawing lacks, by name, with the first
/// point that needs it.
type Need = (bool, String, u32);

/// The blocks and linetypes `work` draws with that the drawing lacks, each
/// with the first point that needs it.
fn missing_names(doc: &document::Document, work: &linework::Linework) -> Vec<Need> {
    let mut out: Vec<Need> = Vec::new();
    let mut need = |block: bool, name: &str, point: u32| {
        let have = if block {
            doc.block_records.contains(name)
        } else {
            fixed_linetype(name) || doc.line_types.contains(name)
        };
        if !have
            && !out
                .iter()
                .any(|(b, n, _)| *b == block && n.eq_ignore_ascii_case(name))
        {
            out.push((block, name.to_string(), point));
        }
    };
    for line in &work.lines {
        if !line.style.linetype.is_empty() {
            need(
                false,
                &line.style.linetype,
                line.points.first().copied().unwrap_or(0),
            );
        }
    }
    for p in &work.points {
        if !p.style.symbol.is_empty() {
            need(true, &p.style.symbol, p.number);
        }
    }
    out
}

/// Copies `names` (blocks and linetypes, with what they need: nested
/// blocks, layers, the text styles and shape files of complex linetypes)
/// from the library drawing at `library` into `doc`, as DesignCenter adds
/// them. A shape file the drawing would not find next to itself is pointed
/// at the one beside the library. A linetype the library lacks comes from
/// the program's linetype catalog when that has it (`DASHED`, `FENCELINE1`
/// …). A warning for each name it could not copy.
fn copy_from_library(
    doc: &mut document::Document,
    library: Option<&std::path::Path>,
    names: &[Need],
) -> (Vec<Warning>, bool) {
    let mut warnings = Vec::new();
    let missing =
        |doc: &mut document::Document, names: &[&Need], why: &str, warnings: &mut Vec<Warning>| {
            for (block, name, point) in names {
                if !*block && crate::catalog::linetypes::ensure_catalog_linetype(doc, name) {
                    continue;
                }
                if *block && crate::entities::survey_symbols::ensure_survey_symbol(doc, name) {
                    continue;
                }
                let what = if *block { "block" } else { "linetype" };
                warnings.push(Warning {
                    point: *point,
                    message: format!("{what} {name} {why}; left out"),
                });
            }
        };
    let all: Vec<&Need> = names.iter().collect();
    let Some(path) = library else {
        missing(
            doc,
            &all,
            "is not in the drawing and the code table names no library",
            &mut warnings,
        );
        return (warnings, false);
    };
    let source = match crate::io::load_file(path) {
        Ok(source) => source,
        Err(e) => {
            missing(
                doc,
                &all,
                &format!(
                    "is not in the drawing and the library {} cannot be read ({e})",
                    path.display()
                ),
                &mut warnings,
            );
            return (warnings, false);
        }
    };
    let (found, absent): (Vec<&Need>, Vec<&Need>) =
        all.into_iter().partition(|(block, name, _)| {
            if *block {
                source.block_records.contains(name)
            } else {
                source.line_types.contains(name)
            }
        });
    missing(
        doc,
        &absent,
        &format!("is not in the drawing or the library {}", path.display()),
        &mut warnings,
    );
    if found.is_empty() {
        return (warnings, false);
    }
    use document::entities::{Insert, Line as CadLine};
    let probes: Vec<EntityType> = found
        .iter()
        .map(|(block, name, _)| {
            let mut e = if *block {
                EntityType::Insert(Box::new(Insert::new(name.clone(), Vector3::ZERO)))
            } else {
                let mut line = CadLine::new();
                line.common.linetype = name.clone();
                EntityType::Line(line)
            };
            // Layer 0 is in every drawing, so the probe brings no other layer.
            e.common_mut().layer = "0".to_string();
            e
        })
        .collect();
    let deps = crate::app::ClipboardDeps::capture(&source, &probes);
    let blocks_before = doc.block_records.len();
    crate::app::command_driver::clipboard::merge_named_content(doc, &deps);
    let library_dir = path.parent();
    let drawing_dir = crate::io::drawing_dir(doc).map(std::path::Path::to_path_buf);
    // Shape-file styles often have no name, so they are matched by their file.
    let files: Vec<&str> = deps
        .linetype_styles
        .iter()
        .filter(|s| s.is_shape_file && !s.font_file.is_empty())
        .map(|s| s.font_file.as_str())
        .collect();
    for own in doc.text_styles.iter_mut() {
        if !own.is_shape_file || !files.iter().any(|f| f.eq_ignore_ascii_case(&own.font_file)) {
            continue;
        }
        let file = own.font_file.clone();
        if crate::text::shape_files::find_shape_file(&file, drawing_dir.as_deref()).is_some() {
            continue;
        }
        if let Some(found) = crate::text::shape_files::find_shape_file(&file, library_dir) {
            own.font_file = found;
        }
    }
    (warnings, doc.block_records.len() > blocks_before)
}

/// A warning at the first point of `line`.
fn warn(line: &Line, message: String) -> Warning {
    Warning {
        point: line.points.first().copied().unwrap_or(0),
        message: format!("{}: {message}", line.code),
    }
}

fn start_processlinework(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let mut words = command_text.trim_start().splitn(3, char::is_whitespace);
    let _verb = words.next();
    let sub = words
        .next()
        .map(str::to_ascii_uppercase)
        .filter(|s| !s.is_empty());
    let rest = words.next().map(|p| p.trim().trim_matches('"').to_string());
    match (sub.as_deref(), rest) {
        (None, _) => {
            let doc = &app.tabs[i].scene.session.document;
            let selected: Vec<u32> = app.tabs[i]
                .scene
                .selected_handles_in_order()
                .into_iter()
                .filter_map(|h| doc.get_entity(h).and_then(cogo_number))
                .collect();
            if !selected.is_empty() {
                app.tabs[i].scene.session.deselect_all();
                app.process_linework(i, &selected);
                return Some(app.finish_dispatch(command_text));
            }
            let command = crate::command::KeywordCommand::new(
                "PROCESSLINEWORK",
                PROMPT,
                vec![
                    ("Group", "GROUP", None),
                    ("Table", "TABLE", None),
                    ("Output", "OUTPUT", None),
                ],
            )
            .with_default("GROUP");
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("GROUP"), None) => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "PROCESSLINEWORK GROUP",
                "Point group name <_All Points>:",
            );
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("GROUP"), Some(name)) => {
            let name = if name.is_empty() {
                "_All Points".to_string()
            } else {
                name
            };
            let doc = &app.tabs[i].scene.session.document;
            match super::point_tools::point_groups(doc)
                .into_iter()
                .find(|g| g.0.eq_ignore_ascii_case(&name))
            {
                Some(group) => app.process_linework(i, &group.2),
                None => app
                    .command_line
                    .push_error(&crate::tf!("No point group named {}.", name)),
            }
            Some(Task::none())
        }
        (Some("TABLE"), None) if !crate::sys::file_dia() => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "PROCESSLINEWORK TABLE",
                "Enter code table file name:",
            );
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("TABLE"), None) => {
            let filters = vec![(
                crate::t!("Code tables (*.csv)").into_owned(),
                vec!["csv".to_string(), "txt".to_string()],
            )];
            let title = crate::t!("Select Code Table").into_owned();
            Some(Task::perform(
                super::dgn_import::pick(title, filters),
                |path| match path {
                    Some(path) => Message::Command(format!("PROCESSLINEWORK TABLE {path}")),
                    None => Message::Noop,
                },
            ))
        }
        (Some("TABLE"), Some(path)) if path.is_empty() => Some(Task::none()),
        (Some("TABLE"), Some(path)) => {
            match code_table(Some(&path)) {
                Ok((table, _)) => {
                    app.prefs.linework_table = Some(path.clone());
                    app.save_config();
                    app.command_line.push_info(&crate::tf!(
                        "PROCESSLINEWORK: code table {} ({} code(s), {} control word(s)).",
                        path,
                        table.codes.len(),
                        table.controls.len()
                    ));
                }
                Err(e) => app.command_line.push_error(&e),
            }
            Some(Task::none())
        }
        (Some("OUTPUT"), None) => {
            let command = crate::command::KeywordCommand::new(
                "PROCESSLINEWORK OUTPUT",
                OUTPUT_PROMPT,
                vec![
                    ("Polylines", "POLYLINES", None),
                    ("Figures", "FIGURES", None),
                    ("Featurelines", "FEATURELINES", None),
                ],
            )
            .with_default(app.linework_output().keyword());
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("OUTPUT"), Some(word)) => {
            match Output::parse(&word) {
                Some(output) => {
                    app.prefs.linework_output = Some(output.keyword().to_string());
                    app.save_config();
                    app.command_line.push_info(&crate::tf!(
                        "PROCESSLINEWORK: lines are written as {}.",
                        output_name(output)
                    ));
                }
                None => app
                    .command_line
                    .push_error(&crate::tf!("Unknown PROCESSLINEWORK output: {}", word)),
            }
            Some(Task::none())
        }
        (Some(other), _) => {
            app.command_line
                .push_error(&crate::tf!("Unknown PROCESSLINEWORK option: {}", other));
            Some(Task::none())
        }
    }
}

/// The line as a feature line of the drawing's site.
fn add_feature_line(
    doc: &mut document::Document,
    line: &linework::Line,
    site: &mut Option<Handle>,
    site_name: &str,
    taken: &mut std::collections::HashSet<String>,
    warnings: &mut Vec<Warning>,
) -> Result<Handle, String> {
    let (vertices, dropped) = linework::path_vertices(line);
    if dropped > 0 {
        warnings.push(warn(
            line,
            format!("{dropped} shot(s) at the plan position of the one before left out of the feature line"),
        ));
    }
    let vertices: Vec<c3d::FeatureLineVertex> = vertices
        .iter()
        .map(|v| c3d::FeatureLineVertex {
            point: Vector3::new(v.at[0], v.at[1], v.at[2]),
            bulge: v.bulge,
            elevation_point: false,
        })
        .collect();
    let name = linework::unique_name(&line.name, taken);
    let made =
        super::super::civil::add_on_site(doc, site, site_name, |doc, s| {
            c3d::add_feature_line_vertices(doc, s, &name, &vertices, Some(line.layer.as_str()))
        })
        .map_err(|e| e.to_string());
    if made.is_err() {
        taken.remove(&name.to_uppercase());
    }
    made
}

/// Point symbols: the code's block at each point, at its paper size.
fn insert_symbols(
    scene: &mut crate::scene::Scene,
    work: &linework::Linework,
    added: &mut Vec<(Handle, crate::scene::ChangeKind)>,
) {
    // The annotation scale is already drawing units per paper unit (a
    // metre drawing's 1:500 is 1 mm = 0.5 m), as annotative text uses it.
    let paper_to_model = f64::from(scene.display_settings.annotation_scale);
    let positions: std::collections::HashMap<u32, Vector3> = c3d::cogo_points(&scene.session.document)
        .into_iter()
        .map(|p| (p.number, p.position))
        .collect();
    for p in work.points.iter().filter(|p| !p.style.symbol.is_empty()) {
        let doc = &scene.session.document;
        let Some(block) = doc
            .block_records
            .get(&p.style.symbol)
            .map(|b| b.name.clone())
        else {
            continue;
        };
        let Some(&at) = positions.get(&p.number) else {
            continue;
        };
        let s = p.style.symbol_size * paper_to_model;
        let mut insert = document::entities::Insert::new(block, at).with_scale(s, s, s);
        insert.common.layer = p.layer.clone();
        if let Some(c) = p.style.colour {
            insert.common.color = colour(c);
        }
        let h = scene.add_entity(EntityType::Insert(Box::new(insert)));
        added.push((h, crate::scene::ChangeKind::Added));
    }
}

impl OpenCADStudio {
    /// The output PROCESSLINEWORK writes: the user's last choice, else 3D
    /// polylines.
    pub(crate) fn linework_output(&self) -> Output {
        self.prefs
            .linework_output
            .as_deref()
            .and_then(Output::parse)
            .unwrap_or_default()
    }

    /// `work`'s lines written as `output` on their layers, as one undo
    /// step: how many were written so; the rest are 3D polylines, each with
    /// a warning at its first point added to `work`. `None` (and nothing
    /// written) when survey figures find no survey database in the drawing.
    pub(crate) fn write_linework(
        &mut self,
        i: usize,
        work: &mut linework::Linework,
        output: Output,
        library: Option<&std::path::Path>,
    ) -> Option<usize> {
        let symbols = work.points.iter().any(|p| !p.style.symbol.is_empty());
        if work.lines.is_empty() && !symbols {
            return Some(0);
        }
        // Survey figures join the drawing's survey database; without one the choice stops
        // here, before anything is written.
        let survey = match output {
            Output::Figures if !work.lines.is_empty() => {
                match super::super::civil::survey_database(&self.tabs[i].scene.session.document) {
                    Ok(db) => Some(db),
                    Err(e) => {
                        self.command_line.push_error(&crate::tf!(
                            "PROCESSLINEWORK: survey figures need the drawing's survey database. {}",
                            e
                        ));
                        return None;
                    }
                }
            }
            _ => None,
        };
        let shapes: Vec<Result<Figure, String>> = match output {
            Output::Figures => work.lines.iter().map(linework::figure).collect(),
            _ => Vec::new(),
        };
        let mut taken = match output {
            Output::Figures => taken_names(&self.tabs[i].scene.session.document, "AECC_SVFIGURE"),
            Output::FeatureLines => {
                taken_names(&self.tabs[i].scene.session.document, "AECC_FEATURE_LINE")
            }
            Output::Polylines => Default::default(),
        };
        self.push_undo_snapshot(i, "PROCESSLINEWORK");
        // The first survey figure is written before anything else (on layer 0, moved to its
        // own layer below): a survey database the writer cannot join refuses it with nothing
        // changed, and the choice stops there.
        let mut first_figure: Option<(usize, Handle)> = None;
        let first_shape = shapes.iter().enumerate().find_map(|(k, shape)| Some((k, shape.as_ref().ok()?)));
        if let (Some(db), Some((k, shape))) = (&survey, first_shape) {
            let name = linework::unique_name(&work.lines[k].name, &mut taken);
            let doc = &mut self.tabs[i].scene.session.document;
            match write_figure(doc, db, &name, shape, None) {
                Ok(h) => first_figure = Some((k, h)),
                Err(e) => {
                    self.discard_last_undo_entry(i);
                    self.command_line.push_error(&crate::tf!(
                        "PROCESSLINEWORK: the drawing's survey database takes no new survey figures. {}",
                        e
                    ));
                    return None;
                }
            }
        }
        let mut added: Vec<(Handle, crate::scene::ChangeKind)> = Vec::new();
        let mut warnings: Vec<Warning> = Vec::new();
        let mut written = 0usize;
        let scene = &mut self.tabs[i].scene;
        // Blocks and linetypes the drawing lacks come from the library, once.
        let missing = missing_names(&scene.session.document, work);
        if !missing.is_empty() {
            let (lacking, new_blocks) =
                copy_from_library(&mut scene.session.document, library, &missing);
            warnings.extend(lacking);
            if new_blocks {
                scene.populate_meshes_from_document();
                scene.bump_geometry();
            }
        }
        let layers = work.lines.iter().map(|l| &l.layer).chain(
            work.points
                .iter()
                .filter(|p| !p.style.symbol.is_empty())
                .map(|p| &p.layer),
        );
        for layer in layers {
            if !scene.session.document.layers.contains(layer) {
                scene.ensure_layer(layer);
            }
        }
        let mut site = super::super::civil::last_site(&scene.session.document);
        let site_name =
            super::super::civil::next_name(&scene.session.document, "AECC_PARCEL", "Site");
        for (k, line) in work.lines.iter().enumerate() {
            let doc = &mut scene.session.document;
            let layer = Some(line.layer.as_str());
            let made: Result<Handle, String> = match (output, &survey) {
                (Output::Figures, Some(db)) => match (&shapes[k], first_figure) {
                    (Err(reason), _) => Err(reason.clone()),
                    (Ok(_), Some((first, h))) if first == k => {
                        put_on_layer(doc, h, &line.layer);
                        Ok(h)
                    }
                    (Ok(shape), _) => {
                        let name = linework::unique_name(&line.name, &mut taken);
                        let made = write_figure(doc, db, &name, shape, layer);
                        if made.is_err() {
                            taken.remove(&name.to_uppercase());
                        }
                        made.map_err(|e| e.to_string())
                    }
                },
                (Output::FeatureLines, _) => {
                    add_feature_line(doc, line, &mut site, &site_name, &mut taken, &mut warnings)
                }
                _ => Ok(add_polyline(scene, line)),
            };
            let h = match made {
                Ok(h) => {
                    written += 1;
                    h
                }
                Err(reason) => {
                    warnings.push(warn(line, format!("{reason}; drawn as a 3D polyline")));
                    add_polyline(scene, line)
                }
            };
            style_entity(&mut scene.session.document, h, &line.style);
            added.push((h, crate::scene::ChangeKind::Added));
        }
        if symbols {
            insert_symbols(scene, work, &mut added);
        }
        work.warnings.extend(warnings);
        scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        Some(written)
    }

    /// The COGO points numbered `numbers` joined into lines on their codes'
    /// layers, written as the chosen output, then the report on the command
    /// line.
    pub(crate) fn process_linework(&mut self, i: usize, numbers: &[u32]) {
        let (table, source) = match code_table(self.prefs.linework_table.as_deref()) {
            Ok(t) => t,
            Err(e) => {
                self.command_line.push_error(&e);
                return;
            }
        };
        let shots = shots(&self.tabs[i].scene.session.document, numbers);
        if shots.is_empty() {
            self.command_line
                .push_error(&crate::t!("PROCESSLINEWORK: no COGO points to process."));
            return;
        }
        let output = self.linework_output();
        let mut work = linework::process(&shots, &table);
        let library = table.library.as_deref().map(|lib| {
            let lib = std::path::Path::new(lib);
            match self
                .prefs
                .linework_table
                .as_deref()
                .map(std::path::Path::new)
            {
                Some(file) if lib.is_relative() => file
                    .parent()
                    .map_or_else(|| lib.to_path_buf(), |dir| dir.join(lib)),
                _ => lib.to_path_buf(),
            }
        });
        let Some(written) = self.write_linework(i, &mut work, output, library.as_deref()) else {
            return;
        };
        self.command_line.push_info(&crate::tf!(
            "PROCESSLINEWORK: {} point(s) with {}: {} line(s), {} point(s), {} warning(s).",
            shots.len(),
            source,
            work.lines.len(),
            work.points.len(),
            work.warnings.len()
        ));
        if output != Output::Polylines {
            self.command_line.push_info(&crate::tf!(
                "PROCESSLINEWORK: {} of {} line(s) written as {}.",
                written,
                work.lines.len(),
                output_name(output)
            ));
        }
        if output == Output::Figures && written > 0 {
            self.command_line.push_info(&crate::t!(
                "PROCESSLINEWORK: survey figures are written flat; the points keep the elevations."
            ));
        }
        for row in linework::report(&work) {
            self.command_line.push_info(&row);
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case("PROCESSLINEWORK")),
    start: start_processlinework,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["PROCESSLINEWORK"]
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;

    /// A new drawing with the points of `csv` (PNEZD) imported from a file,
    /// as IMPORTPOINTS does.
    fn app_with_points(csv: &str, name: &str) -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("points.csv");
        std::fs::write(&file, csv).unwrap();
        let i = app.active_tab;
        app.import_points(i, "PNEZD", &file.to_string_lossy());
        (app, i)
    }

    /// `text` as the command line hands it to the command (spaces kept).
    fn run(app: &mut OpenCADStudio, text: &str) {
        let i = app.active_tab;
        let _ = start_processlinework(app, text, i);
    }

    fn polylines(app: &OpenCADStudio) -> Vec<(String, Vec<[f64; 3]>, bool)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some((
                    p.common.layer.clone(),
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                    p.is_closed(),
                )),
                _ => None,
            })
            .collect()
    }

    const POINTS: &str = "\
1,0,0,10,EP01
2,0,5,10,EP02
3,0,10,10.1,EP01
4,3,3,10,TREE
5,10,5,10,EP02
6,0,20,10.2,EP01 kerb drop
7,50,50,9,PIT1
8,50,52,9,PIT1
9,51,52,9,PIT1
10,60,60,9,XX1
12,61,60,9,XX1
11,70,70,9,TK1
";

    #[test]
    fn coded_points_become_3d_polylines_in_one_undo_step() {
        let (mut app, i) = app_with_points(POINTS, "group");
        assert_eq!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).len(),
            12,
            "the file is imported"
        );
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        assert_eq!(app.command_line.last_error, None);
        let mut lines = polylines(&app);
        lines.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())));
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[0].0, "PIT");
        assert!(lines[0].2, "the pit closes");
        assert_eq!(lines[0].1.len(), 4, "3 shots near 90° make a rectangle");
        assert_eq!(
            lines[1],
            (
                "ROAD-EDGE".to_string(),
                vec![[5.0, 0.0, 10.0], [5.0, 10.0, 10.0]],
                false
            ),
            "EP02 (N=5)"
        );
        assert_eq!(
            lines[2],
            (
                "ROAD-EDGE".to_string(),
                vec![[0.0, 0.0, 10.0], [10.0, 0.0, 10.1], [20.0, 0.0, 10.2]],
                false
            ),
            "EP01 joins across the others"
        );
        assert_eq!(lines[3].0, "UNKNOWN-FEATURES");
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc.layers.contains("ROAD-EDGE") && doc.layers.contains("PIT"));
        let log: String = app
            .command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect();
        assert!(
            log.contains("Point 10: code XX1 is not in the code table"),
            "{log}"
        );
        assert!(
            log.contains("Point 11: TK1: a line code with one shot"),
            "{log}"
        );
        let doc = &app.tabs[i].scene.session.document;
        let plain = document::entities::Polyline3D::from_points(Vec::new()).common;
        for e in doc.entities() {
            if let EntityType::Polyline3D(p) = e {
                assert_eq!(
                    (&p.common.linetype, p.common.linetype_scale, p.common.color),
                    (&plain.linetype, plain.linetype_scale, plain.color),
                    "a table without the drawing columns draws as before"
                );
            }
        }
        assert_eq!(inserts(&app).len(), 0, "and inserts no symbols");
        let _ = app.update(crate::app::Message::History(
            crate::ui::messages::HistoryMsg::Undo,
        ));
        assert!(polylines(&app).is_empty(), "one undo takes back every line");
        assert_eq!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).len(),
            12,
            "the points stay"
        );
    }

    #[test]
    fn a_picked_table_is_remembered_and_a_bad_one_refused() {
        let (mut app, _) = app_with_points("1,0,0,0,AB1\n2,1,0,0,AB1\n", "table");
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_table", std::process::id()));
        let good = dir.join("codes.csv");
        std::fs::write(
            &good,
            "code,type,layer,rule,description\nAB,line,MY-LAYER,,\n",
        )
        .unwrap();
        let bad = dir.join("bad.csv");
        std::fs::write(&bad, "AB,arc,X,,\n").unwrap();
        run(
            &mut app,
            &format!("PROCESSLINEWORK TABLE {}", bad.to_string_lossy()),
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("line 1: unknown type")),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(app.prefs.linework_table, None);
        let path = good.to_string_lossy().to_string();
        run(&mut app, &format!("PROCESSLINEWORK TABLE {path}"));
        assert_eq!(app.prefs.linework_table.as_deref(), Some(path.as_str()));
        run(&mut app, "PROCESSLINEWORK GROUP ");
        let lines = polylines(&app);
        assert_eq!(lines.len(), 1, "an empty group name is _All Points");
        assert_eq!(lines[0].0, "MY-LAYER");
    }

    /// The drawing's Civil 3D records of class `dxf`.
    fn civil_of(app: &OpenCADStudio, dxf: &str) -> Vec<Handle> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == dxf => {
                        Some(x.common.handle)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// A 3-point arc (a half circle of radius 5, clockwise, rising 1 m), a
    /// second string of the same code, a closed pit and a tree, at easting
    /// `e` and northing `n` (PNEZD).
    fn arc_points(e: f64, n: f64) -> String {
        [
            (1, -3.0, 0.0, 0.0, "EP1"),
            (2, 0.0, 0.0, 0.0, "EP1 BC"),
            (3, 5.0, 5.0, 0.5, "EP1"),
            (4, 10.0, 0.0, 1.0, "EP1 EC"),
            (5, 10.0, -3.0, 1.0, "EP1"),
            (6, 0.0, 20.0, 2.0, "EP2"),
            (7, 10.0, 20.0, 2.0, "EP2"),
            (8, 50.0, 50.0, 9.0, "PIT1"),
            (9, 50.0, 52.0, 9.0, "PIT1"),
            (10, 51.0, 52.0, 9.0, "PIT1"),
            (11, 51.0, 50.0, 9.1, "PIT1"),
            (12, 30.0, 30.0, 5.0, "TREE"),
        ]
        .iter()
        .map(|(p, x, y, z, d)| format!("{p},{},{},{z},{d}\n", n + y, e + x))
        .collect()
    }

    #[test]
    fn feature_lines_keep_names_layers_and_true_arcs_at_survey_coordinates() {
        let q = (std::f64::consts::PI / 8.0).tan();
        for (e, n) in [(0.0, 0.0), (500_000.0, 6_000_000.0)] {
            let (mut app, i) = app_with_points(&arc_points(e, n), &format!("fl{}", e as i64));
            run(&mut app, "PROCESSLINEWORK OUTPUT featurelines");
            assert_eq!(app.prefs.linework_output.as_deref(), Some("FEATURELINES"));
            run(&mut app, "PROCESSLINEWORK GROUP _All Points");
            assert_eq!(app.command_line.last_error, None);
            assert!(
                polylines(&app).is_empty(),
                "no line falls back to a 3D polyline"
            );
            let lines = civil_of(&app, "AECC_FEATURE_LINE");
            assert_eq!(lines.len(), 3, "EP1, EP2 and the pit");
            let doc = &app.tabs[i].scene.session.document;
            let named = |h: Handle| -> (String, String, Vec<c3d::FeatureLineVertex>) {
                let Some(EntityType::Extended(x)) = doc.get_entity(h) else {
                    unreachable!()
                };
                let document::entities::ExtendedEntityData::Civil(a) = &x.data else {
                    unreachable!()
                };
                (
                    a.feature_line_name().unwrap().0,
                    x.common.layer.clone(),
                    c3d::feature_line_vertices(doc, h).expect("the feature line reads back"),
                )
            };
            let mut got: Vec<_> = lines.iter().map(|h| named(*h)).collect();
            got.sort_by(|a, b| a.0.cmp(&b.0));
            let names: Vec<(&str, &str)> =
                got.iter().map(|g| (g.0.as_str(), g.1.as_str())).collect();
            assert_eq!(
                names,
                vec![("EP", "ROAD-EDGE"), ("EP (2)", "ROAD-EDGE"), ("PIT", "PIT")],
                "bare code names, counted on when repeated"
            );
            let ep = &got[0].2;
            let want = [
                ([-3.0, 0.0, 0.0], 0.0),
                ([0.0, 0.0, 0.0], -q),
                ([5.0, 5.0, 0.5], -q),
                ([10.0, 0.0, 1.0], 0.0),
                ([10.0, -3.0, 1.0], 0.0),
            ];
            assert_eq!(ep.len(), want.len(), "{ep:?}");
            for (v, (at, bulge)) in ep.iter().zip(want) {
                assert!(
                    (v.point.x - e - at[0]).abs() < 1e-6
                        && (v.point.y - n - at[1]).abs() < 1e-6
                        && (v.point.z - at[2]).abs() < 1e-9,
                    "{v:?} at {e}, {n}"
                );
                assert!(
                    (v.bulge - bulge).abs() < 1e-9,
                    "a true arc: {} for {bulge}",
                    v.bulge
                );
            }
            assert!(ep.iter().all(|v| !v.elevation_point));
            let pit = &got[2].2;
            assert_eq!(pit.len(), 5, "the pit closes on its first point: {pit:?}");
            assert_eq!(
                (pit[0].point.x, pit[0].point.y),
                (pit[4].point.x, pit[4].point.y)
            );
            assert!((pit[3].point.z - 9.1).abs() < 1e-9, "the elevations stay");
            let log: String = app
                .command_line
                .history
                .iter()
                .map(|e| format!("{}\n", e.text))
                .collect();
            assert!(
                log.contains("3 of 3 line(s) written as feature lines"),
                "{log}"
            );
            let _ = app.update(crate::app::Message::History(
                crate::ui::messages::HistoryMsg::Undo,
            ));
            assert!(
                civil_of(&app, "AECC_FEATURE_LINE").is_empty(),
                "one undo takes back every line"
            );
            assert!(
                civil_of(&app, "AECC_PARCEL").is_empty(),
                "and the site made for them"
            );
        }
    }

    #[test]
    fn survey_figures_stop_without_the_drawing_s_survey_database() {
        let (mut app, i) = app_with_points(&arc_points(500_000.0, 6_000_000.0), "figures");
        run(&mut app, "PROCESSLINEWORK OUTPUT Figures");
        assert_eq!(app.linework_output(), Output::Figures);
        let undo_before = app.tabs[i].history.undo_stack.len();
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains("survey database"), "{error}");
        assert!(
            polylines(&app).is_empty() && civil_of(&app, "AECC_SVFIGURE").is_empty(),
            "nothing is written"
        );
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            undo_before,
            "and nothing is put on the undo list"
        );
        run(&mut app, "PROCESSLINEWORK OUTPUT blocks");
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.contains("Unknown PROCESSLINEWORK output")));
        assert_eq!(
            app.linework_output(),
            Output::Figures,
            "a wrong word keeps the choice"
        );
    }

    /// The drawing's block references: block, layer, insertion point, scale, colour.
    fn inserts(app: &OpenCADStudio) -> Vec<(String, String, Vector3, f64, document::types::Color)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Insert(b) => Some((
                    b.block_name.clone(),
                    b.common.layer.clone(),
                    b.insert_point,
                    b.x_scale(),
                    b.common.color,
                )),
                _ => None,
            })
            .collect()
    }

    /// A linetype with a text element, as a `.lin` file writes it.
    const FENCE_LIN: &str = "*FENCE-TEXT,Fence ---F---F---\nA,1.0,-0.25,[\"F\",STANDARD,S=0.2,R=0.0,X=-0.1,Y=-0.1],-0.25\n";

    /// A library drawing `symbols.dxf` in `dir/lib`: a `VALVE` block (a
    /// circle of radius 0.5) and the complex linetype `FENCE-TEXT`.
    fn library(dir: &std::path::Path) {
        let mut lib = OpenCADStudio::new_for_test();
        lib.automation_op(r#"{"op":"new"}"#);
        let i = lib.active_tab;
        let mut circle = document::entities::Circle::new();
        circle.radius = 0.5;
        lib.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Circle(circle)],
        );
        let doc = &mut lib.tabs[i].scene.session.document;
        assert_eq!(
            crate::catalog::linetypes::populate_document_from_source(doc, FENCE_LIN, None),
            1
        );
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        crate::io::save(doc, &dir.join("lib").join("symbols.dxf")).unwrap();
    }

    fn log(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect()
    }

    /// Valves at survey coordinates, a fence and a water main (both two
    /// shots), and a tree whose symbol no drawing has.
    fn styled_points() -> String {
        let (e, n) = (500_000.0, 6_000_000.0);
        [
            (1, 0.0, 0.0, 10.0, "VALVE"),
            (2, 3.25, 4.5, 10.5, "VALVE"),
            (3, 0.0, 10.0, 11.0, "FL1"),
            (4, 20.0, 10.0, 11.0, "FL1"),
            (5, 0.0, 20.0, 9.0, "WM1"),
            (6, 20.0, 20.0, 9.0, "WM1"),
            (7, 9.0, 9.0, 12.0, "TREE"),
        ]
        .iter()
        .map(|(p, x, y, z, d)| format!("{p},{},{},{z},{d}\n", n + y, e + x))
        .collect()
    }

    const STYLED_TABLE: &str = "\
code,type,layer,rule,description,linetype,ltscale,colour,symbol,symbol_size
FL,line,FENCE,open,Fence,FENCE-TEXT,0.5,\"255,128,0\",,
WM,line,WATER,open,Water main,DASHED,,blue,,
VALVE,point,WATER,,Valve,,,,VALVE,
TREE,point,VEGETATION,,Tree,,,green,TREE,3
,library,,,lib/symbols.dxf
";

    /// `app` with the table `STYLED_TABLE` (library beside it) picked and
    /// the annotation scale 1:500.
    fn styled_app(name: &str) -> (OpenCADStudio, usize) {
        let (mut app, i) = app_with_points(&styled_points(), name);
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_{name}", std::process::id()));
        library(&dir);
        let table = dir.join("codes.csv");
        std::fs::write(&table, STYLED_TABLE).unwrap();
        run(
            &mut app,
            &format!("PROCESSLINEWORK TABLE {}", table.to_string_lossy()),
        );
        assert_eq!(app.command_line.last_error, None);
        let doc = &mut app.tabs[i].scene.session.document;
        crate::scene::annotative::ensure_scale_object(
            doc,
            // A metre drawing: 1 mm on paper is 0.5 m.
            &document::objects::Scale::new("1:500", 1.0, 0.5),
        );
        assert!(app.tabs[i]
            .scene
            .set_annotation_scale_named("1:500")
            .is_some());
        (app, i)
    }

    #[test]
    fn symbols_and_linetypes_come_from_the_library_once_in_one_undo_step() {
        let (mut app, i) = styled_app("styled");
        {
            let doc = &app.tabs[i].scene.session.document;
            assert!(!doc.block_records.contains("VALVE") && !doc.line_types.contains("FENCE-TEXT"));
        }
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        assert_eq!(app.command_line.last_error, None);
        let doc = &app.tabs[i].scene.session.document;
        assert!(
            doc.block_records.contains("VALVE"),
            "the block is copied in"
        );
        let fence = doc
            .line_types
            .get("FENCE-TEXT")
            .expect("the linetype is copied in");
        let text = fence
            .elements
            .iter()
            .find_map(|el| match &el.complex {
                Some(c) => match &c.content {
                    document::tables::LineTypeComplexContent::Text { text } => {
                        Some((text.clone(), c.style_handle))
                    }
                    _ => None,
                },
                None => None,
            })
            .expect("with its text element");
        assert_eq!(text.0, "F");
        assert!(
            doc.text_styles.iter().any(|s| s.handle == text.1),
            "whose text style is in the drawing"
        );
        assert!(
            doc.line_types.contains("DASHED"),
            "from the program's catalog"
        );
        // Symbols: at the point, on the code's layer, 2 mm at 1:500 = 1 m.
        let mut got = inserts(&app);
        got.sort_by(|a, b| a.2.x.total_cmp(&b.2.x));
        // TREE (3 mm, green) is the survey symbol: the library has none.
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!((got[2].0.as_str(), got[2].1.as_str()), ("TREE", "VEGETATION"));
        for ((block, layer, at, scale, colour), (x, y, z)) in got.iter().zip([
            (500_000.0, 6_000_000.0, 10.0),
            (500_003.25, 6_000_004.5, 10.5),
        ]) {
            assert_eq!((block.as_str(), layer.as_str()), ("VALVE", "WATER"));
            assert_eq!(*at, Vector3::new(x, y, z), "exactly at the COGO point");
            assert!((scale - 1.0).abs() < 1e-12, "scale {scale}");
            assert_eq!(*colour, document::types::Color::ByLayer);
        }
        // Lines: linetype, linetype scale and colour.
        let doc = &app.tabs[i].scene.session.document;
        let mut lines: Vec<(String, String, f64, document::types::Color)> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some((
                    p.common.layer.clone(),
                    p.common.linetype.clone(),
                    p.common.linetype_scale,
                    p.common.color,
                )),
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            lines,
            vec![
                (
                    "FENCE".to_string(),
                    "FENCE-TEXT".to_string(),
                    0.5,
                    document::types::Color::Rgb {
                        r: 255,
                        g: 128,
                        b: 0
                    }
                ),
                (
                    "WATER".to_string(),
                    "DASHED".to_string(),
                    1.0,
                    document::types::Color::Index(5)
                ),
            ]
        );
        let text = log(&app);
        // The library has no TREE: the survey symbol of that name fills in.
        assert!(!text.contains("block TREE"), "{text}");
        assert!(app.tabs[i].scene.session.document.block_records.contains("TREE"));
        assert_eq!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).len(),
            7,
            "the COGO points stay"
        );
        // A second run uses what the first copied in: no second definition.
        let blocks = app.tabs[i].scene.session.document.block_records.len();
        let linetypes = app.tabs[i].scene.session.document.line_types.len();
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        let doc = &app.tabs[i].scene.session.document;
        assert_eq!(doc.block_records.len(), blocks);
        assert_eq!(doc.line_types.len(), linetypes);
        assert_eq!(inserts(&app).len(), 6);
        // Each run is one undo step, the copied definitions with it.
        let undo = |app: &mut OpenCADStudio| {
            let _ = app.update(crate::app::Message::History(
                crate::ui::messages::HistoryMsg::Undo,
            ));
        };
        undo(&mut app);
        assert_eq!(inserts(&app).len(), 3);
        assert_eq!(polylines(&app).len(), 2);
        undo(&mut app);
        assert!(inserts(&app).is_empty() && polylines(&app).is_empty());
        let doc = &app.tabs[i].scene.session.document;
        assert!(!doc.block_records.contains("VALVE") && !doc.line_types.contains("FENCE-TEXT"));
        assert_eq!(c3d::cogo_points(doc).len(), 7);
    }

    #[test]
    fn feature_lines_take_the_style_and_a_missing_library_only_warns() {
        let (mut app, i) = styled_app("styled_fl");
        run(&mut app, "PROCESSLINEWORK OUTPUT featurelines");
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        assert_eq!(app.command_line.last_error, None);
        let doc = &app.tabs[i].scene.session.document;
        let styled: Vec<(String, f64)> = civil_of(&app, "AECC_FEATURE_LINE")
            .into_iter()
            .filter_map(|h| doc.get_entity(h))
            .map(|e| (e.common().linetype.clone(), e.common().linetype_scale))
            .collect();
        assert!(
            styled.contains(&("FENCE-TEXT".to_string(), 0.5)) && styled.len() == 2,
            "{styled:?}"
        );
        // A table whose library is not there: the lines and points are still drawn.
        let (mut app, _) = app_with_points(&styled_points(), "nolib");
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_nolib", std::process::id()));
        let table = dir.join("codes.csv");
        std::fs::write(
            &table,
            STYLED_TABLE.replace("lib/symbols.dxf", "nowhere.dxf"),
        )
        .unwrap();
        run(
            &mut app,
            &format!("PROCESSLINEWORK TABLE {}", table.to_string_lossy()),
        );
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        assert_eq!(app.command_line.last_error, None);
        assert_eq!(polylines(&app).len(), 2);
        // VALVE and TREE are survey symbols, so they are drawn without it.
        assert_eq!(inserts(&app).len(), 3);
        let text = log(&app);
        assert!(!text.contains("block VALVE"), "{text}");
        assert!(
            text.contains("Point 3: linetype FENCE-TEXT is not in the drawing"),
            "{text}"
        );
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert!(
            doc.line_types.contains("DASHED"),
            "the catalog still serves"
        );
    }

    #[test]
    fn the_example_table_parses() {
        let (table, _) = code_table(None).unwrap();
        assert!(table.codes.iter().any(|c| c.code == "EP"));
    }
}
