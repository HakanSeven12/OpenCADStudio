//! Undo sweep: each command in a list runs on the same small drawing, and
//! must add one undo step, be taken back exactly by UNDO and put back
//! exactly by REDO. "Exactly" is the whole document as a DXF save writes it,
//! so a change the undo recorder misses shows wherever it lands: an entity,
//! a table, a block or an object.

use super::*;
use crate::scene::pick::grip::GripEdit;
use document::entities::{Arc, Circle, Insert, Line, LwPolyline, Text};
use document::types::{Vector2, Vector3};
use document::EntityType;
use std::collections::HashMap;
use crate::ui::window::layers::LayerMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::block_definition::BlockDefMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::TextInlineMsg;

/// The drawing every command starts from: lines (one crossing another, one
/// continuing another), a circle, an arc, a polyline, a text and an insert
/// of a one-line block, on layers `0` and `Walls`; nothing to undo.
struct Drawing {
    line: u64,
    upright: u64,
    crossing: u64,
    circle: u64,
    arc: u64,
    polyline: u64,
    text: u64,
    insert: u64,
}

fn drawing() -> (OpenCADStudio, Drawing) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"-LAYER NEW Walls"}"#);
    let tab = app.active_tab;
    let line = |a: [f64; 2], b: [f64; 2]| {
        EntityType::Line(Line::from_points(
            Vector3::new(a[0], a[1], 0.0),
            Vector3::new(b[0], b[1], 0.0),
        ))
    };
    let scene = &mut app.tabs[tab].scene;
    scene.define_block_raw("BLK", Vector3::ZERO, vec![line([0.0, 0.0], [4.0, 0.0])]);
    let mut on_walls = line([0.0, 0.0], [10.0, 0.0]);
    on_walls.common_mut().layer = "Walls".to_string();
    let mut arc = Arc::new();
    arc.center = Vector3::new(30.0, 5.0, 0.0);
    arc.radius = 3.0;
    arc.end_angle = std::f64::consts::PI;
    let mut text = Text::new();
    text.value = "Hello".to_string();
    text.insertion_point = Vector3::new(0.0, 40.0, 0.0);
    text.height = 2.0;
    let polyline = LwPolyline::from_points(vec![
        Vector2::new(0.0, 20.0),
        Vector2::new(10.0, 20.0),
        Vector2::new(10.0, 30.0),
    ]);
    let drawing = Drawing {
        line: scene.add_entity(on_walls).value(),
        upright: scene.add_entity(line([10.0, 0.0], [10.0, 10.0])).value(),
        crossing: scene.add_entity(line([5.0, -5.0], [5.0, 15.0])).value(),
        circle: scene
            .add_entity(EntityType::Circle(Circle::from_coords(20.0, 5.0, 0.0, 3.0)))
            .value(),
        arc: scene.add_entity(EntityType::Arc(arc)).value(),
        polyline: scene.add_entity(EntityType::LwPolyline(polyline)).value(),
        text: scene.add_entity(EntityType::Text(Box::new(text))).value(),
        insert: scene
            .add_entity(EntityType::Insert(Box::new(Insert::new(
                "BLK",
                Vector3::new(40.0, 0.0, 0.0),
            ))))
            .value(),
    };
    app.tabs[tab].history = Default::default();
    (app, drawing)
}

/// The document as a DXF save writes it. Handles at or above the
/// document's next handle are the ones the writer hands out for its own
/// objects during the save; they depend on how far the handle seed has
/// advanced (handles are not reused after an undo), so they are renamed in
/// the order they appear. Every handle the document holds is kept as it is.
fn snapshot(app: &OpenCADStudio) -> String {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let seed = doc.next_handle();
    let bytes = crate::io::save_to_bytes(doc, "dxf", document::DxfVersion::AC1032).expect("save");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut out = String::new();
    for pair in lines.chunks(2) {
        let code: i32 = pair[0].trim().parse().unwrap_or(-1);
        let mut value = pair.get(1).copied().unwrap_or("").to_string();
        // Group codes whose value is a handle: the entity's own, its
        // owner's, and the soft and hard pointers and owners.
        if matches!(code, 5 | 105 | 320..=369 | 390 | 1005)
            && u64::from_str_radix(value.trim(), 16).is_ok_and(|h| h >= seed)
        {
            let next = format!("#{}", renamed.len());
            value = renamed.entry(value).or_insert(next).clone();
        }
        out.push_str(pair[0]);
        out.push('\n');
        out.push_str(&value);
        out.push('\n');
    }
    out
}

/// The first lines where two snapshots differ, with the line before each.
fn first_differences(a: &str, b: &str) -> String {
    let a: Vec<&str> = a.lines().collect();
    let b: Vec<&str> = b.lines().collect();
    let mut out = Vec::new();
    if a.len() != b.len() {
        out.push(format!("{} lines, then {}", a.len(), b.len()));
    }
    for (k, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            let before = if k > 0 { a[k - 1].trim() } else { "" };
            out.push(format!("line {k} (after {before:?}): {x:?}, then {y:?}"));
            if out.len() >= 4 {
                break;
            }
        }
    }
    out.join("; ")
}

/// The commands, as typed on the command line. Objects are given by handle.
fn commands(d: &Drawing) -> Vec<String> {
    let h = |v: u64| format!("{v:X}");
    vec![
        // Drawing.
        "LINE 0,50 10,50 ".to_string(),
        "CIRCLE 0,60 2".to_string(),
        "PLINE 0,70 10,70 10,80 ".to_string(),
        "ELLIPSE 0,100 10,100 3".to_string(),
        "RECTANG 0,110 10,120".to_string(),
        "POLYGON 6 0,130 C 5".to_string(),
        "SPLINE 0,140 5,145 10,140 ENTER".to_string(),
        "DIMLINEAR 0,0 10,0 5,-3".to_string(),
        "-INSERT BLK 50,50 1 1 0".to_string(),
        "TEXT 0,60 2 0 Hello".to_string(),
        // A pick point inside the circle.
        "HATCH 20,5".to_string(),
        // Modifying.
        format!("MOVE {} ENTER 0,0 5,5", h(d.line)),
        format!("COPY {} ENTER 20,5 25,5 ENTER", h(d.circle)),
        format!("ROTATE {} ENTER 10,0 30", h(d.upright)),
        format!("SCALE {} ENTER 20,5 2", h(d.circle)),
        format!("MIRROR {} ENTER 0,10 10,10 N", h(d.line)),
        format!("ERASE {} ENTER", h(d.crossing)),
        format!("ERASE {} {} ENTER", h(d.arc), h(d.text)),
        format!("OFFSET 2 {} 5,1 ENTER", h(d.line)),
        format!("TRIM {} ENTER {} ENTER", h(d.crossing), h(d.line)),
        format!("EXTEND {} ENTER {} ENTER", h(d.upright), h(d.line)),
        "FILLET R 1 2,0 10,2".to_string(),
        "CHAMFER D 1 1 2,0 10,2".to_string(),
        "STRETCH C 9,-1 11,11 ENTER 0,0 2,0".to_string(),
        format!("BREAK {} 2,0 4,0", h(d.line)),
        format!("ARRAY {} ENTER R 2 2 10 10", h(d.circle)),
        format!("EXPLODE {} ENTER", h(d.polyline)),
        format!("EXPLODE {} ENTER", h(d.insert)),
        format!("PEDIT {} C X", h(d.polyline)),
        // Two picks: the line on `Walls` and the upright line at its end.
        "JOIN 2,0 10,5 ENTER".to_string(),
        format!("-BLOCK Fitting 0,0 {} {} ENTER", h(d.circle), h(d.arc)),
        // The layer table.
        "-LAYER NEW Doors".to_string(),
        "-LAYER OFF Walls ".to_string(),
        "-LAYER COLOR 1 Walls ".to_string(),
        "-LAYER FREEZE Walls ".to_string(),
        "LAYER NEW Doors".to_string(),
        "LAYER OFF Walls".to_string(),
        "LAYER COLOR 1 Walls".to_string(),
        "LAYER FREEZE Walls".to_string(),
        "LAYER LOCK Walls".to_string(),
        // The layout table.
        "-LAYOUT NEW Sheet".to_string(),
        "-LAYOUT RENAME Layout1 Plan".to_string(),
        "-LAYOUT COPY Layout1 Copy".to_string(),
    ]
}

/// One action of a case: what the user does through one of the app's doors.
enum Step {
    /// A command line, as typed. It must complete.
    Run(String),
    /// A command line made from the drawing as it stands, for an object a
    /// setup step made: its handle is known only after that step. It must
    /// complete.
    RunWith(Box<dyn Fn(&OpenCADStudio) -> String>),
    /// A command line that must stop with the named editor open (the
    /// `blocked_by` of the automation reply).
    Open(String, &'static str),
    /// An automation request other than `run` (a selection, for example).
    Op(serde_json::Value),
    /// A message, as a palette, a dialog or an editor sends it.
    Send(Box<Message>),
    /// Work with the pointer in the viewport (a grip drag, for example).
    Pointer(Box<dyn Fn(&mut OpenCADStudio)>),
    /// One input to the command in progress, as a pick in the viewport or a
    /// word on the command line gives it. `StepInput` has no `Clone`, so the
    /// step makes it when it runs, from the drawing as it stands then (an
    /// object a setup step made).
    Feed(Box<dyn Fn(&OpenCADStudio) -> crate::command::StepInput>),
}

/// A case of more than one action: its name for the report, and its steps.
struct Case {
    name: String,
    steps: Vec<Step>,
}

/// Changes made through the Properties palette: the object is selected, then
/// the palette sends its message.
fn palette_cases(d: &Drawing) -> Vec<Case> {
    use document::types::{Color, LineWeight};
    let case = |name: &str, handle: u64, message: Message| Case {
        name: format!("Properties palette: {name}"),
        steps: vec![
            Step::Op(serde_json::json!({
                "op": "select", "clear": true, "handles": [format!("{handle:X}")]
            })),
            Step::Send(Box::new(message)),
        ],
    };
    vec![
        case(
            "layer",
            d.circle,
            Message::Prop(PropMsg::LayerChanged("Walls".to_string())),
        ),
        case("color", d.line, Message::Prop(PropMsg::ColorChanged(Color::Index(1)))),
        case(
            "lineweight",
            d.arc,
            Message::Prop(PropMsg::LwChanged(LineWeight::W0_50)),
        ),
        case(
            "linetype",
            d.polyline,
            Message::Prop(PropMsg::LinetypeChanged("Continuous".to_string())),
        ),
    ]
}

/// Changes of the current layer, colour, lineweight and linetype: nothing is
/// selected, and the Properties palette or the ribbon sends its message.
fn current_value_cases() -> Vec<Case> {
    use document::types::{Color, LineWeight};
    let case = |name: &str, message: Message| Case {
        name: format!("Nothing selected: {name}"),
        steps: vec![
            Step::Op(serde_json::json!({"op": "select", "clear": true, "handles": []})),
            Step::Send(Box::new(message)),
        ],
    };
    let (layer, linetype) = ("Walls".to_string(), "Continuous".to_string());
    vec![
        case("palette layer", Message::Prop(PropMsg::LayerChanged(layer.clone()))),
        case("palette color", Message::Prop(PropMsg::ColorChanged(Color::Index(1)))),
        case(
            "palette lineweight",
            Message::Prop(PropMsg::LwChanged(LineWeight::W0_50)),
        ),
        case(
            "palette linetype",
            Message::Prop(PropMsg::LinetypeChanged(linetype.clone())),
        ),
        case("ribbon layer", Message::Ribbon(RibbonMsg::LayerChanged(layer))),
        case("ribbon color", Message::Ribbon(RibbonMsg::ColorChanged(Color::Index(1)))),
        case(
            "ribbon lineweight",
            Message::Ribbon(RibbonMsg::LineweightChanged(LineWeight::W0_50)),
        ),
        case("ribbon linetype", Message::Ribbon(RibbonMsg::LinetypeChanged(linetype))),
    ]
}

/// Text made in an editor: the command stops with the editor open, the text
/// goes in, and the editor's OK commits it.
fn editor_cases() -> Vec<Case> {
    vec![
        Case {
            name: "MTEXT in the editor".to_string(),
            steps: vec![
                Step::Open("MTEXT 0,50 20,40".to_string(), "mtext_editor"),
                Step::Send(Box::new(Message::MText(MTextMsg::Insert("Notes".to_string())))),
                Step::Send(Box::new(Message::MText(MTextMsg::Ok))),
            ],
        },
        Case {
            name: "TEXT in the in-place editor".to_string(),
            steps: vec![
                Step::Open("TEXT 0,60 2 0".to_string(), "text_editor"),
                Step::Send(Box::new(Message::TextInline(TextInlineMsg::Input("Hello".to_string())))),
                Step::Send(Box::new(Message::TextInline(TextInlineMsg::Ok))),
            ],
        },
        // The command ends before its editor opens: the text the editor
        // commits must still be one undo step with what the command made.
        Case {
            name: "MLEADER with its text".to_string(),
            steps: vec![
                Step::Open("MLEADER 0,0 10,10".to_string(), "mtext_editor"),
                Step::Send(Box::new(Message::MText(MTextMsg::Insert(
                    "Note".to_string(),
                )))),
                Step::Send(Box::new(Message::MText(MTextMsg::Ok))),
            ],
        },
        Case {
            name: "LEADER with MTEXT text".to_string(),
            steps: vec![
                Step::Open("LEADER 0,0 10,10 ENTER ENTER M".to_string(), "mtext_editor"),
                Step::Send(Box::new(Message::MText(MTextMsg::Insert(
                    "Note".to_string(),
                )))),
                Step::Send(Box::new(Message::MText(MTextMsg::Ok))),
            ],
        },
    ]
}

/// Changes made in the layer palette and in the Block Definition window.
fn window_cases(d: &Drawing) -> Vec<Case> {
    let layer = |name: &str, message: Message| Case {
        name: format!("Layer palette: {name}"),
        steps: vec![
            // LAYER with no arguments opens the palette and changes nothing.
            Step::Run("LAYER".to_string()),
            Step::Send(Box::new(message)),
        ],
    };
    let walls = || "Walls".to_string();
    vec![
        layer("visible", Message::Layer(LayerMsg::ToggleVisible(walls()))),
        layer("lock", Message::Layer(LayerMsg::ToggleLock(walls()))),
        layer("freeze", Message::Layer(LayerMsg::ToggleFreeze(walls()))),
        layer("plot", Message::Layer(LayerMsg::TogglePlot(walls()))),
        layer("new layer", Message::Layer(LayerMsg::New)),
        Case {
            name: "Block Definition window".to_string(),
            steps: vec![
                Step::Op(serde_json::json!({
                    "op": "select",
                    "clear": true,
                    "handles": [format!("{:X}", d.circle), format!("{:X}", d.arc)]
                })),
                Step::Open("BLOCK".to_string(), "modal:BlockDefinition"),
                Step::Send(Box::new(Message::BlockDef(BlockDefMsg::Name("Fitting".to_string())))),
                Step::Send(Box::new(Message::BlockDef(BlockDefMsg::Apply))),
            ],
        },
    ]
}

/// Commands in paper space and in the block editor: the setup steps go
/// there (and can draw something first), then one command draws.
fn place_cases() -> Vec<(Vec<Step>, Case)> {
    let run = |command: &str| Step::Run(command.to_string());
    let case = |place: &str, setup: &[&str], command: &str| {
        (
            setup.iter().map(|step| run(step)).collect(),
            Case {
                name: format!("{place}: {command}"),
                steps: vec![run(command)],
            },
        )
    };
    vec![
        case("Paper space", &["TILEMODE 0"], "LINE 1,1 5,5 "),
        case("Paper space", &["TILEMODE 0"], "CIRCLE 3,3 1"),
        case("Paper space", &["TILEMODE 0"], "MVIEW 1,1 8,6"),
        case("Block editor", &["-BEDIT BLK"], "LINE 0,1 4,1 "),
        // The setup adds an undo step of its own, which is not counted.
        case(
            "Block editor after a line",
            &["-BEDIT BLK", "LINE 0,1 4,1 "],
            "CIRCLE 1,1 1",
        ),
    ]
}

/// Commands that take a pick of an object, or work on the selection.
fn pick_cases(d: &Drawing) -> Vec<Case> {
    use crate::command::StepInput;
    let run = |command: &str| Step::Run(command.to_string());
    let open = |command: &str| Step::Open(command.to_string(), "command");
    let feed = |input: fn(&Drawing) -> StepInput| {
        let d = Drawing { ..*d };
        Step::Feed(Box::new(move |_| input(&d)))
    };
    let word =
        |text: &'static str| Step::Feed(Box::new(move |_| StepInput::Text(text.to_string())));
    let select = |object: u64| {
        Step::Op(serde_json::json!({
            "op": "select", "clear": true, "handles": [format!("{object:X}")]
        }))
    };
    vec![
        Case {
            name: "LENGTHEN by a delta".to_string(),
            steps: vec![
                open("LENGTHEN"),
                word("DE"),
                word("2"),
                feed(|d| {
                    StepInput::EntityPick(
                        document::Handle::new(d.line),
                        glam::DVec3::new(9.0, 0.0, 0.0),
                    )
                }),
                feed(|_| StepInput::Enter),
            ],
        },
        Case {
            name: "MATCHPROP from the line to the circle".to_string(),
            steps: vec![
                open("MATCHPROP"),
                feed(|d| {
                    StepInput::EntityPick(
                        document::Handle::new(d.line),
                        glam::DVec3::new(2.0, 0.0, 0.0),
                    )
                }),
                feed(|d| StepInput::SelectionComplete(vec![document::Handle::new(d.circle)])),
                feed(|_| StepInput::Enter),
            ],
        },
        Case {
            name: "DRAWORDER to the back".to_string(),
            steps: vec![select(d.line), run("DRAWORDER BACK")],
        },
        Case {
            name: "DRAWORDER to the front".to_string(),
            steps: vec![select(d.line), run("DRAWORDER FRONT")],
        },
    ]
}

/// The newest object that `keep` accepts.
fn newest_handle(app: &OpenCADStudio, keep: fn(&EntityType) -> bool) -> document::Handle {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| keep(entity))
        .map(|entity| entity.common().handle)
        .max_by_key(|handle| handle.value())
        .expect("a setup step made the object")
}

/// The handle of the newest object that `keep` accepts, as typed.
fn newest(app: &OpenCADStudio, keep: fn(&EntityType) -> bool) -> String {
    format!("{:X}", newest_handle(app, keep).value())
}

/// The objects that `keep` accepts, the oldest first.
fn handles_of(app: &OpenCADStudio, keep: fn(&EntityType) -> bool) -> Vec<document::Handle> {
    let mut handles: Vec<document::Handle> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| keep(entity))
        .map(|entity| entity.common().handle)
        .collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

fn is_mline(entity: &EntityType) -> bool {
    matches!(entity, EntityType::MLine(_))
}

fn is_line(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Line(_))
}

fn is_dimension(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Dimension(_))
}

/// A case that needs objects of its own first: the setup lines run before
/// the snapshot, so only the case's own steps must be undone.
fn with_setup(setup: &[&str], name: &str, steps: Vec<Step>) -> (Vec<Step>, Case) {
    (
        setup
            .iter()
            .map(|line| Step::Run(line.to_string()))
            .collect(),
        Case {
            name: name.to_string(),
            steps,
        },
    )
}

/// A linear dimension whose dimension line crosses the crossing line at 5,-3.
const DIMENSION: &str = "DIMLINEAR 0,0 10,0 5,-3";

/// Annotation commands that no other test runs.
fn annotation_cases(d: &Drawing) -> Vec<(Vec<Step>, Case)> {
    use crate::command::StepInput;
    let on_dimension = |name: &str, line: fn(String) -> String| {
        with_setup(
            &[DIMENSION],
            name,
            vec![Step::RunWith(Box::new(move |app: &OpenCADStudio| {
                line(newest(app, is_dimension))
            }))],
        )
    };
    let text = format!("{:X}", d.text);
    vec![
        with_setup(
            &[],
            "LEADER with one line of text",
            vec![Step::Run("LEADER 0,0 10,10 ENTER Note ENTER".to_string())],
        ),
        on_dimension("DIMBREAK at the crossing line", |dim| {
            format!("DIMBREAK {dim} A")
        }),
        on_dimension("DIMTEDIT to the left", |dim| format!("DIMTEDIT {dim} L")),
        on_dimension("DIMJOGLINE", |dim| format!("DIMJOGLINE {dim} 3,-3")),
        // The command line takes no handle at "Select objects", so the
        // selection comes as a finished one, as a pick in the viewport ends.
        with_setup(
            &[DIMENSION],
            "DIMEDIT rotates the text",
            vec![
                Step::Open("DIMEDIT".to_string(), "command"),
                Step::Feed(Box::new(|_| StepInput::Text("R".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Text("30".to_string()))),
                Step::Feed(Box::new(|app: &OpenCADStudio| {
                    StepInput::SelectionComplete(vec![newest_handle(app, is_dimension)])
                })),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
        with_setup(
            &[DIMENSION],
            "DIMOVERRIDE of the text height",
            vec![
                // DIMOVERRIDE changes the objects selected before it starts:
                // the dimension is picked first, as a click selects it.
                Step::Pointer(Box::new(|app: &mut OpenCADStudio| {
                    let dimension = newest_handle(app, is_dimension);
                    let tab = app.active_tab;
                    app.tabs[tab].scene.select_entities(&[dimension]);
                })),
                Step::Open("DIMOVERRIDE".to_string(), "command"),
                Step::Feed(Box::new(|_| StepInput::Text("DIMTXT".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Text("5".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
        with_setup(
            &[],
            "SCALETEXT to a new height",
            vec![Step::Run(format!("SCALETEXT {text} ENTER ENTER 4"))],
        ),
    ]
}

/// Drawing and modifying commands that no other test runs.
fn draw_and_modify_cases(d: &Drawing) -> Vec<(Vec<Step>, Case)> {
    use crate::command::StepInput;
    let circle = format!("{:X}", d.circle);
    let upright = document::Handle::new(d.upright);
    vec![
        with_setup(
            &[],
            "ARC by center, start and end",
            vec![Step::Run("ARC_CSE 0,90 5,90 0,95".to_string())],
        ),
        with_setup(
            &[],
            "MINSERT of two rows and three columns",
            vec![Step::Run("MINSERT BLK 50,50 1 1 0 2 3 10 10".to_string())],
        ),
        // A line through the circle; EXTRIM cuts it inside the circle.
        with_setup(
            &["LINE 15,5 25,5 "],
            "EXTRIM inside the circle",
            vec![Step::Run(format!("EXTRIM {circle} 20,5"))],
        ),
        // This line lies wholly in the circle: only Erase takes it.
        with_setup(
            &["LINE 19,5 21,5 "],
            "EXTRIM erasing what is inside the circle",
            vec![Step::Run(format!("EXTRIM {circle} E 20,5"))],
        ),
        // A copy of the upright line on top of it; -OVERKILL deletes one.
        // (OVERKILL itself opens its settings dialog after the selection.)
        with_setup(
            &["LINE 10,0 10,10 "],
            "-OVERKILL of a duplicate line",
            vec![
                Step::Open("-OVERKILL".to_string(), "command"),
                Step::Feed(Box::new(move |app: &OpenCADStudio| {
                    StepInput::SelectionComplete(vec![upright, newest_handle(app, is_line)])
                })),
                Step::Feed(Box::new(|_| StepInput::Enter)),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
    ]
}

/// The other ways to draw an arc, a circle and a rectangle, and the
/// commands that edit a polyline, a text, a multiline or a group.
fn draw_group_cases(d: &Drawing) -> Vec<(Vec<Step>, Case)> {
    use crate::command::StepInput;
    use glam::DVec3;
    let circle = format!("{:X}", d.circle);
    let polyline = document::Handle::new(d.polyline);
    let text = document::Handle::new(d.text);
    let (line, upright) = (
        document::Handle::new(d.line),
        document::Handle::new(d.upright),
    );
    let run =
        |name: &str, command: &str| with_setup(&[], name, vec![Step::Run(command.to_string())]);
    vec![
        run(
            "ARC by center, start and chord length",
            "ARC_CSL 0,90 5,90 4",
        ),
        run(
            "ARC by start, center and chord length",
            "ARC_SCL 5,90 0,90 4",
        ),
        run("ARC by start, center and angle", "ARC_SCA 5,90 0,90 90"),
        run("ARC by center, start and angle", "ARC_CSA 0,90 5,90 90"),
        run("ARC by start, end and angle", "ARC_SEA 5,90 0,95 90"),
        run("ARC by start, end and direction", "ARC_SED 5,90 0,95 90"),
        run("ARC by start, end and radius", "ARC_SER 5,90 0,95 6"),
        run("ARC by start, center and end", "ARC_SCE 5,90 0,90 0,95"),
        run("CIRCLE by center and diameter", "CIRCLE_CD 0,110 4"),
        run("RECTANG from its center", "RECT_CEN 20,110 24,112"),
        run("RECTANG rotated", "RECT_ROT 40,110 50,115 4"),
        run("DIMCENTER of the circle", &format!("DIMCENTER {circle}")),
        // A typed point does not pick an object at these prompts: the
        // rows give the pick as a click on the drawing gives it.
        with_setup(
            &[],
            "ADDVERTEX on the polyline",
            vec![
                Step::Open("ADDVERTEX".to_string(), "command"),
                Step::Feed(Box::new(move |_| {
                    StepInput::EntityPick(polyline, DVec3::new(5.0, 20.0, 0.0))
                })),
                Step::Feed(Box::new(|_| StepInput::Point(DVec3::new(5.0, 18.0, 0.0)))),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
        with_setup(
            &[],
            "DELVERTEX of the polyline",
            vec![
                Step::Open("DELVERTEX".to_string(), "command"),
                Step::Feed(Box::new(move |_| {
                    StepInput::EntityPick(polyline, DVec3::new(10.0, 20.0, 0.0))
                })),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
        run(
            "REVERSE of the polyline",
            &format!("REVERSE {:X}", d.polyline),
        ),
        with_setup(
            &[],
            "TORIENT of the text",
            vec![
                Step::Open("TORIENT".to_string(), "command"),
                Step::Feed(Box::new(move |_| StepInput::SelectionComplete(vec![text]))),
                Step::Feed(Box::new(|_| StepInput::Enter)),
                Step::Feed(Box::new(|_| StepInput::Text("90".to_string()))),
            ],
        ),
        with_setup(&[], "GROUP of two lines", group(line, upright)),
        // The group is made first; UNGROUP must give it back on UNDO.
        (
            group(line, upright),
            Case {
                name: "UNGROUP of a group of two lines".to_string(),
                steps: vec![
                    Step::Open("UNGROUP".to_string(), "command"),
                    Step::Feed(Box::new(move |_| StepInput::SelectionComplete(vec![line]))),
                    Step::Feed(Box::new(|_| StepInput::Enter)),
                ],
            },
        ),
        with_setup(
            &[],
            "-ATTDEF of a tag",
            vec![
                Step::Open("-ATTDEF".to_string(), "command"),
                Step::Feed(Box::new(|_| StepInput::Enter)),
                Step::Feed(Box::new(|_| StepInput::Text("ROOM".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Text("Room".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Text("101".to_string()))),
                Step::Feed(Box::new(|_| StepInput::Point(DVec3::new(0.0, 150.0, 0.0)))),
                Step::Feed(Box::new(|_| StepInput::Enter)),
                Step::Feed(Box::new(|_| StepInput::Enter)),
            ],
        ),
        with_setup(
            &["MLINE 0,130 20,130 ", "MLINE 10,120 10,140 "],
            "MLEDIT closed cross",
            vec![
                Step::Open("MLEDIT".to_string(), "command"),
                Step::Feed(Box::new(|_| StepInput::Text("CC".to_string()))),
                Step::Feed(Box::new(|app: &OpenCADStudio| {
                    let across = handles_of(app, is_mline)[0];
                    StepInput::EntityPick(across, DVec3::new(5.0, 130.0, 0.0))
                })),
                Step::Feed(Box::new(|app: &OpenCADStudio| {
                    StepInput::EntityPick(
                        newest_handle(app, is_mline),
                        DVec3::new(10.0, 125.0, 0.0),
                    )
                })),
            ],
        ),
    ]
}

/// GROUP of `first` and `second`, named PAIR.
fn group(first: document::Handle, second: document::Handle) -> Vec<Step> {
    use crate::command::StepInput;
    vec![
        Step::Open("GROUP".to_string(), "command"),
        Step::Feed(Box::new(move |_| {
            StepInput::SelectionComplete(vec![first, second])
        })),
        Step::Feed(Box::new(|_| StepInput::Enter)),
        Step::Feed(Box::new(|_| StepInput::Text("PAIR".to_string()))),
    ]
}

/// A drag of each grip of each object of the drawing: the grip is taken, the
/// pointer moves two times, and the button is released.
fn grip_cases(app: &OpenCADStudio, d: &Drawing) -> Vec<Case> {
    let objects = [
        ("line", d.line),
        ("upright line", d.upright),
        ("crossing line", d.crossing),
        ("circle", d.circle),
        ("arc", d.arc),
        ("polyline", d.polyline),
        ("text", d.text),
        ("insert", d.insert),
    ];
    let document = &app.tabs[app.active_tab].scene.session.document;
    let mut cases = Vec::new();
    for (name, value) in objects {
        let handle = document::Handle::new(value);
        let entity = document.get_entity(handle).expect("the object");
        for grip in crate::scene::view::dispatch::grips(entity) {
            let (id, is_midpoint, world) = (grip.id, grip.is_midpoint, grip.world);
            cases.push(Case {
                name: format!("Grip {id} of the {name}"),
                steps: vec![Step::Pointer(Box::new(move |app: &mut OpenCADStudio| {
                    let tab = app.active_tab;
                    app.snapper.snap_enabled = false;
                    app.snapper.grid_snap_on = false;
                    app.snapper.otrack_enabled = false;
                    app.drafting_settings.ortho_mode = false;
                    app.prefs.polar = false;
                    app.tabs[tab].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
                    app.tabs[tab].active_grip =
                        Some(GripEdit::single(handle, id, is_midpoint, world));
                    for cursor in [Point::new(520.0, 220.0), Point::new(490.0, 180.0)] {
                        let _ = app.on_viewport_move(cursor);
                    }
                    let _ = app.on_viewport_left_release();
                }))],
            });
        }
    }
    cases
}

/// What is wrong with `command` on the drawing, if anything: it must
/// complete, change the document, add one undo step, and be taken back by
/// UNDO and put back by REDO exactly.
fn check(command: &str) -> Vec<String> {
    check_steps(command, &[Step::Run(command.to_string())])
}

/// Runs `command` as typed; it must complete.
fn run_to_end(app: &mut OpenCADStudio, name: &str, command: &str) -> Result<(), String> {
    let result = app.automation_op(&serde_json::json!({"op": "run", "cmd": command}).to_string());
    if result["status"] != "completed" {
        return Err(format!("{name}: {command}: did not complete: {result}"));
    }
    Ok(())
}

/// Does the steps in order; the reason, if one of them cannot be done.
fn run_steps(app: &mut OpenCADStudio, name: &str, steps: &[Step]) -> Result<(), String> {
    for step in steps {
        match step {
            Step::Run(command) => run_to_end(app, name, command)?,
            Step::RunWith(make) => {
                let command = make(app);
                run_to_end(app, name, &command)?;
            }
            Step::Open(command, editor) => {
                let result = app
                    .automation_op(&serde_json::json!({"op": "run", "cmd": command}).to_string());
                if result["status"] != "waiting_input" || result["blocked_by"] != *editor {
                    return Err(format!("{name}: did not open the {editor}: {result}"));
                }
            }
            Step::Op(request) => {
                let result = app.automation_op(&request.to_string());
                if result["ok"] == false {
                    return Err(format!("{name}: {request} failed: {result}"));
                }
                // The app builds the palette again after each change of the
                // selection; the automation request does not.
                app.refresh_properties();
            }
            Step::Send(message) => {
                let _ = app.update(Message::clone(message));
            }
            Step::Pointer(action) => {
                action(app);
                app.finish_all_pending_history();
            }
            Step::Feed(make) => {
                let input = make(app);
                let _ = app.feed_command(input);
                // The app closes an undo record at the end of each message;
                // a direct call does not go through there.
                app.finish_all_pending_history();
            }
        }
    }
    Ok(())
}

/// `check` for a case of several steps. A step that selects or opens
/// something must not change the document by itself: the steps together
/// must change it, and add one undo step.
fn check_steps(name: &str, steps: &[Step]) -> Vec<String> {
    check_after(name, &[], steps)
}

/// The steps that UNDO can take back on the active tab: all the entries of
/// one command are one step.
fn undo_steps(app: &OpenCADStudio) -> usize {
    let tab = app.active_tab;
    app.tabs[tab]
        .history
        .undo_stack
        .step_labels(app.open_command_run(tab))
        .len()
}

/// `check_steps` in a place that the `setup` steps go to first (a layout,
/// the block editor). The drawing after the setup is the one that UNDO must
/// give back, and the setup's own undo steps are not counted.
fn check_after(name: &str, setup: &[Step], steps: &[Step]) -> Vec<String> {
    let (mut app, _) = drawing();
    if let Err(failure) = run_steps(&mut app, name, setup) {
        return vec![failure];
    }
    let steps_before = undo_steps(&app);
    let before = snapshot(&app);
    if let Err(failure) = run_steps(&mut app, name, steps) {
        return vec![failure];
    }
    let after = snapshot(&app);
    if after == before {
        return vec![format!("{name}: changed nothing")];
    }
    let mut failures = Vec::new();
    let steps = undo_steps(&app) - steps_before;
    if steps != 1 {
        failures.push(format!("{name}: {steps} undo steps"));
    }
    app.undo_active_tab();
    let undone = snapshot(&app);
    if undone != before {
        failures.push(format!(
            "{name}: UNDO: {}",
            first_differences(&before, &undone)
        ));
    }
    app.redo_active_tab();
    let redone = snapshot(&app);
    if redone != after {
        failures.push(format!(
            "{name}: REDO: {}",
            first_differences(&after, &redone)
        ));
    }
    failures
}

/// Each command adds one undo step; UNDO gives back the drawing it started
/// from and REDO the drawing it made, both exactly.
#[test]
fn every_command_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = commands(&d).iter().flat_map(|c| check(c)).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for a change that the Properties palette makes to the selection.
#[test]
fn every_palette_change_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = palette_cases(&d)
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for text that an editor makes.
#[test]
fn every_change_of_a_current_value_is_undone_and_redone_exactly() {
    let failures: Vec<String> = current_value_cases()
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_editor_commit_is_undone_and_redone_exactly() {
    let failures: Vec<String> = editor_cases()
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for a change in the layer palette or the Block Definition window.
#[test]
fn every_window_change_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = window_cases(&d)
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for a command in paper space or in the block editor.
#[test]
fn every_command_in_another_place_is_undone_and_redone_exactly() {
    let failures: Vec<String> = place_cases()
        .iter()
        .flat_map(|(setup, case)| check_after(&case.name, setup, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for a command that takes a pick or works on the selection.
#[test]
fn every_command_with_a_pick_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = pick_cases(&d)
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for a drag of each grip of each object.
#[test]
fn every_grip_drag_is_undone_and_redone_exactly() {
    let (app, d) = drawing();
    let cases = grip_cases(&app, &d);
    // A sweep with no case would pass: the drawing has 25 grips now.
    assert!(cases.len() >= 25, "{} grips", cases.len());
    let failures: Vec<String> = cases
        .iter()
        .flat_map(|case| check_steps(&case.name, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The comparison itself: two saves of one drawing are the same, and a
/// change to one entity shows.
#[test]
fn the_snapshot_is_stable_and_sees_a_change() {
    let (mut app, d) = drawing();
    let first = snapshot(&app);
    assert_eq!(first, snapshot(&app));
    let tab = app.active_tab;
    let circle = document::Handle::new(d.circle);
    if let Some(EntityType::Circle(c)) = app.tabs[tab].scene.session.document.get_entity_mut(circle) {
        c.radius = 3.5;
    }
    assert_ne!(first, snapshot(&app));
}

#[test]
fn every_annotation_command_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = annotation_cases(&d)
        .iter()
        .flat_map(|(setup, case)| check_after(&case.name, setup, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_draw_and_modify_command_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = draw_and_modify_cases(&d)
        .iter()
        .flat_map(|(setup, case)| check_after(&case.name, setup, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same for the other ways to draw an arc, a circle and a rectangle,
/// and for the commands that edit a polyline, a text, a multiline or a group.
#[test]
fn every_other_way_to_draw_or_edit_is_undone_and_redone_exactly() {
    let (_, d) = drawing();
    let failures: Vec<String> = draw_group_cases(&d)
        .iter()
        .flat_map(|(setup, case)| check_after(&case.name, setup, &case.steps))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
