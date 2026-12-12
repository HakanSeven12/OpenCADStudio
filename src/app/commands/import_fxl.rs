//! IMPORTFXL: a Trimble feature library (`.fxl`) as a PROCESSLINEWORK code
//! table and its library drawing (#4698).
//!
//! The library is read by `ocs_survey::fxl`. Beside the `.fxl` go
//! `<name>_codes.csv`, the code table (point, line and control codes with
//! their layers, linetypes, colours and symbols), and `<name>_symbols.dxf`,
//! the drawing its `library` row names: a block per symbol (unit size, a
//! circle of radius 0.5 is the full symbol size) and a linetype per line
//! style (paper millimetres). PROCESSLINEWORK then uses the table.
//!
//! A linetype shape names its shape file; the file is looked for beside
//! the library when the linetype is drawn, so it should sit there. Without
//! it the shapes are left out of the drawing, with a warning here.

use document::entities::{Arc, Circle, Line, Text};
use document::tables::linetype::{
    LineType, LineTypeComplexContent, LineTypeComplexData, LineTypeElement,
};
use document::types::{Color, Vector3};
use document::{Document, EntityType, Handle, TableEntry};
use iced::Task;
use ocs_survey::fxl::{FeatureLibrary, Mark, SymbolItem};

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;

fn start_importfxl(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.trim_start().splitn(2, char::is_whitespace);
    let _verb = words.next();
    match words.next().map(|p| p.trim().trim_matches('"').to_string()) {
        Some(path) if path.is_empty() => Some(Task::none()),
        Some(path) => {
            app.import_fxl(&path);
            Some(Task::none())
        }
        None if !crate::sys::file_dia() => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "IMPORTFXL",
                "Enter feature library file name:",
            );
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        None => {
            let filters = vec![(
                crate::t!("Feature libraries (*.fxl)").into_owned(),
                vec!["fxl".to_string()],
            )];
            let title = crate::t!("Import Feature Library").into_owned();
            Some(Task::perform(
                super::dgn_import::pick(title, filters),
                |path| match path {
                    Some(path) => Message::Command(format!("IMPORTFXL {path}")),
                    None => Message::Noop,
                },
            ))
        }
    }
}

/// A block member on layer 0 in colour ByBlock, so the insert's layer and
/// colour show.
fn member(mut e: EntityType) -> EntityType {
    let common = e.common_mut();
    common.layer = "0".to_string();
    common.color = Color::ByBlock;
    e
}

fn at(p: [f64; 2]) -> Vector3 {
    Vector3::new(p[0], p[1], 0.0)
}

/// The entities of a symbol, at unit size about the insertion point.
fn symbol_entities(items: &[SymbolItem]) -> Vec<EntityType> {
    let mut out = Vec::new();
    for item in items {
        match item {
            SymbolItem::Line(points) => {
                for pair in points.windows(2) {
                    out.push(member(EntityType::Line(Line::from_points(
                        at(pair[0]),
                        at(pair[1]),
                    ))));
                }
            }
            SymbolItem::Arc {
                centre,
                radius,
                start_deg,
                sweep_deg,
            } => {
                if sweep_deg.abs() >= 360.0 - 1e-6 {
                    out.push(member(EntityType::Circle(Circle::from_center_radius(
                        at(*centre),
                        *radius,
                    ))));
                    continue;
                }
                // An arc runs counter-clockwise: a clockwise sweep starts at its end.
                let (a, b) = if *sweep_deg >= 0.0 {
                    (*start_deg, start_deg + sweep_deg)
                } else {
                    (start_deg + sweep_deg, *start_deg)
                };
                let mut arc = Arc::new();
                arc.center = at(*centre);
                arc.radius = *radius;
                arc.start_angle = a.to_radians();
                arc.end_angle = b.to_radians();
                out.push(member(EntityType::Arc(arc)));
            }
            SymbolItem::Text {
                text,
                at: p,
                height,
                angle_deg,
            } => {
                let mut t = Text::with_value(text.clone(), at(*p));
                t.height = *height;
                t.rotation = angle_deg.to_radians();
                out.push(member(EntityType::Text(t)));
            }
        }
    }
    out
}

/// The drawing's shape-file style for `file`, added when missing.
fn shape_style(doc: &mut Document, file: &str) -> Handle {
    if let Some(s) = doc
        .text_styles
        .iter()
        .find(|s| s.is_shape_file && s.font_file.eq_ignore_ascii_case(file))
    {
        return s.handle;
    }
    let mut style = document::tables::TextStyle::new("");
    style.handle = doc.allocate_handle();
    style.is_shape_file = true;
    style.font_file = file.to_string();
    let handle = style.handle;
    doc.text_styles.add_allow_duplicate(style);
    handle
}

/// The library drawing of `lib`: a block per symbol, a linetype per line
/// style. A warning for each shape file not beside the library in `dir`.
pub(crate) fn library_drawing(
    lib: &FeatureLibrary,
    dir: Option<&std::path::Path>,
) -> (Document, Vec<String>) {
    let mut doc = Document::new();
    let mut warnings = Vec::new();
    for symbol in &lib.symbols {
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            &symbol.name,
            Vector3::ZERO,
            &symbol_entities(&symbol.items),
        );
    }
    let text_style = doc
        .text_styles
        .iter()
        .find(|s| !s.is_shape_file && s.name.eq_ignore_ascii_case("Standard"))
        .map(|s| s.handle)
        .unwrap_or(Handle::NULL);
    for file in lib.shape_files() {
        // Shape file names are matched with case ignored, as Windows does.
        let beside = dir.is_some_and(|d| {
            std::fs::read_dir(d).is_ok_and(|mut files| {
                files.any(|f| {
                    f.is_ok_and(|f| f.file_name().to_string_lossy().eq_ignore_ascii_case(&file))
                })
            })
        });
        if !beside {
            let uses = lib
                .line_styles
                .iter()
                .filter(|s| s.shape_files().any(|f| f.eq_ignore_ascii_case(&file)))
                .count();
            warnings.push(format!(
                "shape file {file} is not beside the library: the shapes of {uses} linetype(s) will not draw until it is copied there"
            ));
        }
    }
    for style in &lib.line_styles {
        if doc.line_types.contains(&style.name) {
            continue;
        }
        let mut lt = LineType::new(style.name.clone());
        lt.description = style.description.clone();
        for e in &style.elements {
            let complex = e.mark.as_ref().map(|mark| match mark {
                Mark::Text {
                    text,
                    height,
                    x,
                    y,
                    angle_deg,
                } => LineTypeComplexData {
                    content: LineTypeComplexContent::Text { text: text.clone() },
                    style_handle: text_style,
                    scale: *height,
                    rotation: angle_deg.to_radians(),
                    absolute_rotation: false,
                    upright: false,
                    source_flags: 0,
                    offset: [*x, *y],
                },
                Mark::Shape {
                    file,
                    number,
                    scale,
                    x,
                    y,
                    angle_deg,
                    ..
                } => LineTypeComplexData {
                    content: LineTypeComplexContent::Shape {
                        shape_number: *number as i16,
                    },
                    style_handle: shape_style(&mut doc, file),
                    scale: *scale,
                    rotation: angle_deg.to_radians(),
                    absolute_rotation: false,
                    upright: false,
                    source_flags: 0,
                    offset: [*x, *y],
                },
            });
            lt.elements.push(LineTypeElement {
                length: e.length,
                complex,
            });
        }
        lt.pattern_length = style.length;
        lt.set_handle(doc.allocate_handle());
        doc.line_types.add(lt).ok();
    }
    (doc, warnings)
}

/// `<stem><suffix>` beside `path`.
fn beside(path: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}{suffix}"))
}

impl OpenCADStudio {
    /// The feature library at `path` written as a code table and library
    /// drawing beside it; PROCESSLINEWORK then uses the table.
    pub(crate) fn import_fxl(&mut self, path: &str) {
        let file = std::path::Path::new(path);
        let lib = match std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|bytes| ocs_survey::fxl::read(&String::from_utf8_lossy(&bytes)))
        {
            Ok(lib) => lib,
            Err(e) => {
                self.command_line
                    .push_error(&crate::tf!("IMPORTFXL: cannot read {}: {}", path, e));
                return;
            }
        };
        let table = beside(file, "_codes.csv");
        let drawing = beside(file, "_symbols.dxf");
        let (doc, mut warnings) = library_drawing(&lib, file.parent());
        let name = drawing
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let written = crate::io::save(&doc, &drawing).and_then(|()| {
            std::fs::write(&table, ocs_survey::fxl::code_table_csv(&lib, &name))
                .map_err(|e| e.to_string())
        });
        if let Err(e) = written {
            self.command_line.push_error(&crate::tf!(
                "IMPORTFXL: cannot write beside {}: {}",
                path,
                e
            ));
            return;
        }
        warnings.extend(lib.warnings.iter().cloned());
        let table = table.to_string_lossy().into_owned();
        self.prefs.linework_table = Some(table.clone());
        self.save_config();
        self.command_line.push_info(&crate::tf!(
            "IMPORTFXL: {} point code(s), {} line code(s), {} control code(s), {} symbol(s), {} linetype(s), {} warning(s).",
            lib.points.len(),
            lib.lines.len(),
            lib.controls.len(),
            lib.symbols.len(),
            lib.line_styles.len(),
            warnings.len()
        ));
        self.command_line.push_info(&crate::tf!(
            "IMPORTFXL: code table {} and library {} written; PROCESSLINEWORK uses the table.",
            table,
            drawing.to_string_lossy()
        ));
        self.command_line.push_info(&crate::t!(
            "IMPORTFXL: linetypes are paper millimetres; in a metre drawing set LTSCALE to the scale / 1000 (0.5 at 1:500)."
        ));
        for w in warnings {
            self.command_line.push_info(&format!("IMPORTFXL: {w}"));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case("IMPORTFXL")),
    start: start_importfxl,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["IMPORTFXL"]
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::linework::{CodeTable, Colour, Kind, Rule};

    /// A small feature library: a symbol (circle, cross, text and an
    /// element the reader does not know), a line style with a dash, a text
    /// and two shapes in one gap, point, line and polygon codes, and
    /// control codes.
    const FXL: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<FeatureCodingDefinitions SchemaVersion="9.6" xmlns="http://trimble.com/schema/fxl">
  <LineStyleDefinitions Version="3.0" xmlns="http://trimble.com/schema/linestyle">
    <LineStyleDefinition Name="FENCE_T" Description="Fence with text and ticks">
      <Units Reference="Paper" Length="Metric" />
      <PatternType>PartToPath</PatternType>
      <Pattern TotalLength="12.000000" EndLength="4.000000">
        <Line Color="Empty" LineWeight="1">
          <Location X="0.000000" Y="0.000000" />
          <Location X="4.000000" Y="0.000000" />
        </Line>
        <Text Bold="false" Color="Empty" TypeFace="SansSerif">
          <Location X="5.000000" Y="1.250000" />
          <Offset X="0.000000" Y="0.000000" />
          <Height>2.500000</Height>
          <Text>F</Text>
          <Orientation Type="Relative" Angle="0.000000" />
        </Text>
        <Symbol Name="TICK[ticks.shx:1]" Scale="1.000000">
          <Location X="9.000000" Y="0.000000" />
          <Offset X="0.000000" Y="0.000000" />
          <Orientation Type="Relative" Angle="0.000000" />
        </Symbol>
        <Symbol Name="TICK[ticks.shx:1]" Scale="1.000000">
          <Location X="10.000000" Y="0.000000" />
          <Offset X="0.000000" Y="0.000000" />
          <Orientation Type="Relative" Angle="0.000000" />
        </Symbol>
        <Wiggle Amplitude="1" />
      </Pattern>
    </LineStyleDefinition>
  </LineStyleDefinitions>
  <SymbolDefinitions Version="1.0">
    <SymbolDefinition Name="valve_sym">
      <Units Reference="Paper" Length="Metric" />
      <Component Number="1" Name="">
        <Arc Color="Empty">
          <Location X="0.000000" Y="0.000000" />
          <Radius>0.500000</Radius>
          <StartAngle>0.000000</StartAngle>
          <DeltaAngle>360.000000</DeltaAngle>
        </Arc>
        <Arc Color="Empty">
          <Location X="0.000000" Y="0.000000" />
          <Radius>0.250000</Radius>
          <StartAngle>90.000000</StartAngle>
          <DeltaAngle>-90.000000</DeltaAngle>
        </Arc>
        <Line Color="Empty" LineWeight="1">
          <Location X="-0.500000" Y="0.000000" />
          <Location X="0.500000" Y="0.000000" />
        </Line>
        <Text Bold="false" Color="Empty" TypeFace="Courier New">
          <Location X="0.600000" Y="-0.150000" />
          <Height>0.300000</Height>
          <Text>V</Text>
          <Orientation Type="Relative" Angle="0.000000" />
        </Text>
        <Spline Color="Empty" />
      </Component>
    </SymbolDefinition>
  </SymbolDefinitions>
  <ControlCodeDefinitions>
    <ControlCodeDefinition Type="Start" Description="Line - Start" Code="ST" />
    <ControlCodeDefinition Type="Close" Description="Close Line" Code="CL" />
    <ControlCodeDefinition Type="NoJoin" Description="No Join" Code="NJ" />
  </ControlCodeDefinitions>
  <FeatureDefinitions>
    <PointFeatureDefinition Code="VALVE" Name="Water valve" Color="FE000000" Layer="WATER">
      <Symbols>
        <Symbol>
          <DimensionOneValue><FixedValue>2.5</FixedValue></DimensionOneValue>
          <Name>VALVE_SYM</Name>
          <Color>FF0000FF</Color>
          <SymbolName>valve_sym</SymbolName>
          <Scale><FixedValue>1</FixedValue></Scale>
          <Dimensioning>Paper</Dimensioning>
        </Symbol>
      </Symbols>
    </PointFeatureDefinition>
    <PointFeatureDefinition Code="TREE" Name="Tree, single" Color="FE000000" Layer="VEGETATION" />
    <LineFeatureDefinition Code="FL" Name="Fence" Color="FFFF8000" Layer="FENCE" LineStyleName="FENCE_T" LineStyleScale="0.5" />
    <LineFeatureDefinition Code="EP" Name="Edge of pavement" Color="FE000000" Layer="ROAD" LineStyleName="Solid" LineStyleScale="1" />
    <PolygonFeatureDefinition Code="BLD" Name="Building" Color="FE000000" Layer="BUILDING" LineStyleName="Solid" />
  </FeatureDefinitions>
</FeatureCodingDefinitions>
"#;

    fn log(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect()
    }

    /// The test library written to a fresh folder `name`, and imported.
    fn imported(name: &str) -> (OpenCADStudio, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("ocs_fxl_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fxl = dir.join("lib.fxl");
        std::fs::write(&fxl, FXL).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = start_importfxl(&mut app, &format!("IMPORTFXL {}", fxl.to_string_lossy()), 0);
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        (app, dir)
    }

    #[test]
    fn a_feature_library_becomes_a_code_table_and_a_library_drawing() {
        let (app, dir) = imported("table");
        let text = log(&app);
        assert!(
            text.contains("2 point code(s), 3 line code(s), 2 control code(s), 1 symbol(s), 1 linetype(s), 4 warning(s)"),
            "{text}"
        );
        for warning in [
            "shape file ticks.shx is not beside the library",
            "control code type NoJoin",
            "line style element <Wiggle>",
            "symbol element <Spline>",
        ] {
            assert!(text.contains(warning), "{warning}: {text}");
        }
        // The code table reads back with the existing reader.
        let csv_path = dir.join("lib_codes.csv");
        assert_eq!(
            app.prefs.linework_table.as_deref(),
            Some(csv_path.to_string_lossy().as_ref()),
            "PROCESSLINEWORK uses it"
        );
        let table = CodeTable::parse(&std::fs::read_to_string(&csv_path).unwrap()).unwrap();
        assert_eq!(table.library.as_deref(), Some("lib_symbols.dxf"));
        assert_eq!(table.codes.len(), 5);
        let code = |c: &str| table.codes.iter().find(|d| d.code == c).unwrap();
        let valve = code("VALVE");
        assert_eq!((valve.kind, valve.layer.as_str()), (Kind::Point, "WATER"));
        assert_eq!(
            (valve.style.symbol.as_str(), valve.style.symbol_size),
            ("VALVE_SYM", 2.5)
        );
        assert_eq!(
            valve.style.colour,
            Some(Colour::Index(5)),
            "the symbol's blue"
        );
        assert_eq!(code("TREE").description, "Tree, single", "a comma survives");
        assert_eq!(code("TREE").style.symbol, "");
        let fence = code("FL");
        assert_eq!((fence.kind, fence.rule), (Kind::Line, Rule::Open));
        assert_eq!(
            (fence.style.linetype.as_str(), fence.style.ltscale),
            ("FENCE_T", Some(0.5))
        );
        assert_eq!(fence.style.colour, Some(Colour::Rgb(255, 128, 0)));
        assert_eq!(code("EP").style.linetype, "", "solid is ByLayer");
        assert_eq!(code("EP").style.colour, None);
        assert_eq!(code("BLD").rule, Rule::Closed, "a polygon closes");
        assert_eq!(table.controls.len(), 2);
        // The library drawing: the block and the linetype.
        let lib = crate::io::load_file(&dir.join("lib_symbols.dxf")).unwrap();
        let members: Vec<&EntityType> = lib
            .entities()
            .filter(|e| {
                lib.block_records
                    .get("VALVE_SYM")
                    .is_some_and(|b| e.common().owner_handle == b.handle)
            })
            .filter(|e| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)))
            .collect();
        assert_eq!(members.len(), 4, "circle, arc, line and text: {members:?}");
        assert!(members.iter().all(|e| e.common().color == Color::ByBlock));
        assert!(members
            .iter()
            .any(|e| matches!(e, EntityType::Circle(c) if (c.radius - 0.5).abs() < 1e-12)));
        assert!(members.iter().any(|e| matches!(e, EntityType::Arc(a)
            if a.start_angle.abs() < 1e-12 && (a.end_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12)),
            "a clockwise arc runs from its end");
        let lt = lib.line_types.get("FENCE_T").expect("the linetype");
        let lengths: Vec<f64> = lt.elements.iter().map(|e| e.length).collect();
        assert_eq!(
            lengths,
            vec![4.0, -1.0, -4.0, -1.0, -2.0],
            "the gap is cut at each mark"
        );
        assert!((lengths.iter().map(|l| l.abs()).sum::<f64>() - 12.0).abs() < 1e-9);
        assert!(
            (lt.pattern_length - 12.0).abs() < 1e-9,
            "pattern length unchanged"
        );
        let marks: Vec<&LineTypeComplexData> = lt
            .elements
            .iter()
            .filter_map(|e| e.complex.as_ref())
            .collect();
        assert_eq!(marks.len(), 3, "one mark per element");
        assert!(matches!(&marks[0].content, LineTypeComplexContent::Text { text } if text == "F"));
        assert!((marks[0].scale - 2.5).abs() < 1e-12 && (marks[0].offset[1] + 0.0).abs() < 1e-12);
        for shape in &marks[1..] {
            assert!(matches!(
                shape.content,
                LineTypeComplexContent::Shape { shape_number: 1 }
            ));
            let style = lib
                .text_styles
                .iter()
                .find(|s| s.handle == shape.style_handle)
                .unwrap();
            assert!(style.is_shape_file && style.font_file.eq_ignore_ascii_case("ticks.shx"));
        }
    }

    #[test]
    fn processlinework_draws_with_the_imported_table_at_survey_coordinates() {
        let (mut app, dir) = imported("draw");
        let (e, n) = (500_000.0, 6_000_000.0);
        let points: String = [
            (1, 0.0, 0.0, 10.0, "VALVE"),
            (2, 0.0, 10.0, 11.0, "FL1"),
            (3, 20.0, 10.0, 11.0, "FL1"),
            (4, 30.0, 30.0, 9.0, "BLD1"),
            (5, 40.0, 30.0, 9.0, "BLD1"),
            (6, 40.0, 40.0, 9.0, "BLD1 CL"),
        ]
        .iter()
        .map(|(p, x, y, z, d)| format!("{p},{},{},{z},{d}\n", n + y, e + x))
        .collect();
        let file = dir.join("points.csv");
        std::fs::write(&file, points).unwrap();
        let i = app.active_tab;
        app.import_points(i, "PNEZD", &file.to_string_lossy());
        app.process_linework(i, &[1, 2, 3, 4, 5, 6]);
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let doc = &app.tabs[i].scene.session.document;
        let inserts: Vec<(&str, Vector3)> = doc
            .entities()
            .filter_map(|x| match x {
                EntityType::Insert(b) => Some((b.block_name.as_str(), b.insert_point)),
                _ => None,
            })
            .collect();
        assert_eq!(
            inserts,
            vec![("VALVE_SYM", Vector3::new(e, n, 10.0))],
            "the symbol is at the point"
        );
        let mut lines: Vec<(String, String, f64, bool)> = doc
            .entities()
            .filter_map(|x| match x {
                EntityType::Polyline3D(p) => Some((
                    p.common.layer.clone(),
                    p.common.linetype.clone(),
                    p.common.linetype_scale,
                    p.is_closed(),
                )),
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            lines,
            vec![
                ("BUILDING".to_string(), String::new(), 1.0, true),
                ("FENCE".to_string(), "FENCE_T".to_string(), 0.5, false),
            ]
        );
        let fence = doc
            .line_types
            .get("FENCE_T")
            .expect("copied in from the library");
        assert_eq!(
            fence
                .elements
                .iter()
                .filter(|e| e.complex.is_some())
                .count(),
            3
        );
        assert!(doc.block_records.contains("VALVE_SYM"));
    }
}
