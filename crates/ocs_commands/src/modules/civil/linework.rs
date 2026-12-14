//! Process linework (#4434): coded survey points joined into lines by a code
//! table, as the autodraft of other survey packages does. Pure logic, no
//! document: `PROCESSLINEWORK` reads the COGO points and writes what
//! [`process`] returns.
//!
//! The code table is a CSV file, one row per code:
//!
//! ```text
//! code,type,layer,rule,description
//! EP,line,ROAD-EDGE,open,Edge of pavement
//! PIT,line,PIT,closed,Pit outline
//! TREE,point,VEGETATION,,Tree
//! B,control,,start,Begin a new line
//! ,unknown,UNKNOWN-FEATURES,,Layer for codes not in the table
//! ```
//!
//! - `type` `point` never joins; `line` joins; `control` names a control
//!   word (its action in `rule`); `unknown` names the layer of codes not in
//!   the table.
//! - `rule` of a line: `open` (default), `closed`, or `two-point` (a warning
//!   when a line has more than two shots).
//!
//! A raw description is a code, then control words, then a comment:
//! `EP01 B kerb drop` is line `EP` string `01`, begun again here, with the
//! comment "kerb drop". The longest code of the table that starts the field
//! wins (`SPOT` before `SP`); the rest of the field is the string number.
//! Shots with the same code and string number join in order (import order
//! where known, otherwise point number); they need not be consecutive.
//!
//! Optional columns after `description` draw the codes (#4698):
//!
//! ```text
//! code,type,layer,rule,description,linetype,ltscale,colour,symbol,symbol_size
//! FL,line,FENCE,open,Fence,FENCE1,0.5,"255,0,0",,
//! VALVE,point,WATER,,Valve,,,blue,VALVE,2.5
//! ,library,,,symbols.dxf
//! ```
//!
//! - `linetype`, `ltscale`, `colour` (an ACI number 1–255, a name such as
//!   `red`, `ByLayer`, `ByBlock`, or `"r,g,b"` in quotes) style every line
//!   of the code; empty leaves the line ByLayer.
//! - `symbol` names a block inserted at every shot of a point code (and a
//!   line code's shot left as a point); `symbol_size` is its size on paper
//!   in millimetres (default 2), times the annotation scale.
//! - A `library` row names a drawing (path in `description`, relative to
//!   the table file) whose blocks and linetypes are copied in when the
//!   drawing lacks them.
//!
//! With a header row the columns are found by their names, so a table
//! without the new columns reads exactly as before; without one they are
//! taken in the order above.

use std::collections::HashMap;
use std::f64::consts::PI;

/// The layer of codes that are not in the table, when the table names none.
pub const UNKNOWN_LAYER: &str = "UNKNOWN-FEATURES";
/// Degrees off 90° within which a closed line of 3 shots is a rectangle.
pub const RECTANGLE_TOLERANCE_DEG: f64 = 10.0;
/// Chords of a 3D circle through 3 shots.
pub const CIRCLE_SEGMENTS: usize = 36;
/// Degrees of arc per chord when an arc is drawn as straight segments.
pub const ARC_STEP_DEG: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Point,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Open,
    Closed,
    TwoPoint,
}

/// What a control word does to the line it is written on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// This shot begins a new line of the same code.
    Start,
    /// This shot ends the line.
    End,
    /// This shot ends the line and closes it back to its first shot.
    Close,
    /// An arc through 3 points begins here (the middle shot of the run is
    /// the point on the arc).
    ArcStart,
    ArcEnd,
    /// An arc begins here, tangent to the segment before it.
    TangentArcStart,
    TangentArcEnd,
    /// This shot and the next two are on the edge of a circle.
    CircleEdge,
    /// This shot is the centre of a circle: a radius follows the word, or
    /// the next shot is on the edge.
    CircleCentre,
    /// A rectangle: this shot and the next are one side; a width follows
    /// the word (+ right, - left), or a third shot gives it.
    Rectangle,
}

impl Control {
    fn parse(action: &str) -> Option<Control> {
        Some(
            match action
                .trim()
                .to_ascii_lowercase()
                .replace(['_', ' '], "-")
                .as_str()
            {
                "start" | "begin" => Control::Start,
                "end" => Control::End,
                "close" => Control::Close,
                "arc-start" => Control::ArcStart,
                "arc-end" => Control::ArcEnd,
                "tangent-arc-start" => Control::TangentArcStart,
                "tangent-arc-end" => Control::TangentArcEnd,
                "circle-edge" => Control::CircleEdge,
                "circle-centre" | "circle-center" => Control::CircleCentre,
                "rectangle" => Control::Rectangle,
                _ => return None,
            },
        )
    }

    /// Controls a number may follow (a radius, a width).
    fn takes_value(self) -> bool {
        matches!(self, Control::CircleCentre | Control::Rectangle)
    }
}

/// Paper size of a symbol, in millimetres, when the table gives none.
pub const SYMBOL_SIZE_MM: f64 = 2.0;

/// A colour of the code table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    ByLayer,
    ByBlock,
    /// An AutoCAD colour index, 1–255.
    Index(u8),
    Rgb(u8, u8, u8),
}

impl Colour {
    /// `text` as a colour: an index 1–255, a name (`red` … `white`,
    /// `ByLayer`, `ByBlock`) or `r,g,b`.
    pub fn parse(text: &str) -> Option<Colour> {
        let t = text.trim();
        let names = ["red", "yellow", "green", "cyan", "blue", "magenta", "white"];
        if let Some(k) = names.iter().position(|n| n.eq_ignore_ascii_case(t)) {
            return Some(Colour::Index(k as u8 + 1));
        }
        if t.eq_ignore_ascii_case("bylayer") {
            return Some(Colour::ByLayer);
        }
        if t.eq_ignore_ascii_case("byblock") {
            return Some(Colour::ByBlock);
        }
        let parts: Vec<&str> = t.split(',').map(str::trim).collect();
        match parts.as_slice() {
            [n] => n.parse::<u8>().ok().filter(|n| *n >= 1).map(Colour::Index),
            [r, g, b] => Some(Colour::Rgb(
                r.parse().ok()?,
                g.parse().ok()?,
                b.parse().ok()?,
            )),
            _ => None,
        }
    }
}

/// How a code is drawn: the optional columns of its row. The default (all
/// empty) draws as before: ByLayer, no symbol.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// Linetype name; empty is ByLayer.
    pub linetype: String,
    /// Linetype scale; `None` leaves the entity's own (1).
    pub ltscale: Option<f64>,
    /// `None` leaves the colour ByLayer.
    pub colour: Option<Colour>,
    /// Block name of the point symbol; empty is none.
    pub symbol: String,
    /// Symbol size on paper, in millimetres.
    pub symbol_size: f64,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            linetype: String::new(),
            ltscale: None,
            colour: None,
            symbol: String::new(),
            symbol_size: SYMBOL_SIZE_MM,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodeDef {
    pub code: String,
    pub kind: Kind,
    pub layer: String,
    pub rule: Rule,
    pub description: String,
    pub style: Style,
}

/// A code table read from its CSV file.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeTable {
    pub codes: Vec<CodeDef>,
    /// Control words (upper case) and their actions.
    pub controls: Vec<(String, Control)>,
    pub unknown_layer: String,
    /// The library drawing of the `library` row, as written (relative to
    /// the table file unless absolute).
    pub library: Option<String>,
}

impl Default for CodeTable {
    fn default() -> Self {
        CodeTable {
            codes: Vec::new(),
            controls: Vec::new(),
            unknown_layer: UNKNOWN_LAYER.to_string(),
            library: None,
        }
    }
}

/// The columns of a table without a header row, in order.
const COLUMNS: [&str; 10] = [
    "code",
    "type",
    "layer",
    "rule",
    "description",
    "linetype",
    "ltscale",
    "colour",
    "symbol",
    "symbol_size",
];

/// A header field as one of [`COLUMNS`] (`color`, `symbol size`, … read
/// the same).
fn column_name(field: &str) -> String {
    let name = field.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    match name.as_str() {
        "color" => "colour".to_string(),
        "linetype_scale" | "lt_scale" => "ltscale".to_string(),
        "symbolsize" | "size" => "symbol_size".to_string(),
        _ => name,
    }
}

/// A positive number, or `None` for an empty field; an error otherwise.
fn positive(field: &str, what: &str, at: usize) -> Result<Option<f64>, String> {
    if field.is_empty() {
        return Ok(None);
    }
    match field.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(Some(v)),
        _ => Err(format!(
            "line {at}: {what} \"{field}\" is not a positive number"
        )),
    }
}

/// The fields of one CSV line; a field in double quotes may hold commas
/// (`""` is a quote).
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field).trim().to_string()),
            _ => field.push(c),
        }
    }
    fields.push(field.trim().to_string());
    fields
}

impl CodeTable {
    /// The table in `text`. Blank lines and lines starting with `#` are
    /// skipped, and so is a header line whose first field is `code`. An
    /// error names the line (counted from 1) and what is wrong with it.
    pub fn parse(text: &str) -> Result<CodeTable, String> {
        let mut table = CodeTable::default();
        let mut columns: Vec<String> = COLUMNS.iter().map(|c| c.to_string()).collect();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f = csv_fields(line);
            if f.len() > 1 && f[0].eq_ignore_ascii_case("code") && f[1].eq_ignore_ascii_case("type")
            {
                columns = f.iter().map(|c| column_name(c)).collect();
                // A short header leaves the first five columns where they always were.
                for name in &COLUMNS[columns.len().min(5)..5] {
                    columns.push(name.to_string());
                }
                continue;
            }
            let get = |name: &str| {
                columns
                    .iter()
                    .position(|c| c == name)
                    .and_then(|k| f.get(k))
                    .map(String::as_str)
                    .unwrap_or("")
            };
            let (code, kind, layer, rule, description) = (
                get("code"),
                get("type").to_ascii_lowercase(),
                get("layer"),
                get("rule"),
                get("description"),
            );
            let at = n + 1;
            match kind.as_str() {
                "library" => {
                    if description.is_empty() {
                        return Err(format!(
                            "line {at}: the library row needs a drawing in the description column"
                        ));
                    }
                    table.library = Some(description.to_string());
                }
                "unknown" => {
                    if layer.is_empty() {
                        return Err(format!("line {at}: the unknown row needs a layer"));
                    }
                    table.unknown_layer = layer.to_string();
                }
                "control" => {
                    if code.is_empty() || code.contains(char::is_whitespace) {
                        return Err(format!("line {at}: a control word must be one word"));
                    }
                    let Some(action) = Control::parse(rule) else {
                        return Err(format!("line {at}: unknown control action \"{rule}\""));
                    };
                    table.controls.push((code.to_ascii_uppercase(), action));
                }
                "point" | "line" => {
                    if code.is_empty() || code.contains(char::is_whitespace) {
                        return Err(format!("line {at}: a code must be one word"));
                    }
                    let rule = match rule.to_ascii_lowercase().as_str() {
                        "" | "open" => Rule::Open,
                        "closed" => Rule::Closed,
                        "two-point" | "two_point" | "twopoint" => Rule::TwoPoint,
                        other => return Err(format!("line {at}: unknown rule \"{other}\"")),
                    };
                    if table
                        .codes
                        .iter()
                        .any(|c| c.code.eq_ignore_ascii_case(code))
                    {
                        return Err(format!("line {at}: code {code} is listed twice"));
                    }
                    table.codes.push(CodeDef {
                        code: code.to_ascii_uppercase(),
                        kind: if kind == "point" {
                            Kind::Point
                        } else {
                            Kind::Line
                        },
                        layer: if layer.is_empty() {
                            "0".to_string()
                        } else {
                            layer.to_string()
                        },
                        rule,
                        description: description.to_string(),
                        style: Style {
                            linetype: get("linetype").to_string(),
                            ltscale: positive(get("ltscale"), "linetype scale", at)?,
                            colour: match get("colour") {
                                "" => None,
                                c => Some(Colour::parse(c).ok_or_else(|| {
                                    format!("line {at}: unknown colour \"{c}\"")
                                })?),
                            },
                            symbol: get("symbol").to_string(),
                            symbol_size: positive(get("symbol_size"), "symbol size", at)?
                                .unwrap_or(SYMBOL_SIZE_MM),
                        },
                    });
                }
                other => {
                    return Err(format!(
                        "line {at}: unknown type \"{other}\" (point, line, control, unknown or library)"
                    ))
                }
            }
        }
        Ok(table)
    }

    /// The longest code of the table that starts `field`, and the rest of
    /// it (the string number). `None` when no code starts it.
    pub fn split<'a>(&self, field: &'a str) -> Option<(&CodeDef, &'a str)> {
        let upper = field.to_ascii_uppercase();
        self.codes
            .iter()
            .filter(|c| upper.starts_with(&c.code) && field.is_char_boundary(c.code.len()))
            .max_by_key(|c| c.code.len())
            .map(|c| (c, &field[c.code.len()..]))
    }

    fn control(&self, word: &str) -> Option<Control> {
        self.controls
            .iter()
            .find(|(w, _)| w.eq_ignore_ascii_case(word))
            .map(|(_, c)| *c)
    }
}

/// A raw description split into its parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Description {
    /// The field code with its string number (`EP01`), as written.
    pub code: String,
    /// Control words after the code, each with the number that followed it.
    pub controls: Vec<(Control, Option<f64>)>,
    /// The rest: a comment.
    pub comment: String,
}

/// `EP01 B kerb drop` → code `EP01`, controls `[Start]`, comment `kerb drop`.
/// Control words are read only straight after the code; a number after
/// the word of a circle centre or rectangle is its radius or width.
pub fn split_description(raw: &str, table: &CodeTable) -> Description {
    let mut words = raw.split_whitespace().peekable();
    let code = words.next().unwrap_or("").to_string();
    let mut controls = Vec::new();
    while let Some(control) = words.peek().and_then(|w| table.control(w)) {
        words.next();
        let value = if control.takes_value() {
            words
                .peek()
                .filter(|w| table.control(w).is_none())
                .and_then(|w| w.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        } else {
            None
        };
        if value.is_some() {
            words.next();
        }
        controls.push((control, value));
    }
    Description {
        code,
        controls,
        comment: words.collect::<Vec<_>>().join(" "),
    }
}

/// One COGO point to process.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub number: u32,
    /// Easting, northing, elevation.
    pub at: [f64; 3],
    pub description: Option<String>,
    /// Its place in import order, when known.
    pub order: Option<usize>,
}

/// A vertex of a line; `bulge` is the plan arc to the next vertex (the
/// tangent of a quarter of its angle, + anticlockwise), the elevation
/// changing evenly along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub at: [f64; 3],
    pub bulge: f64,
}

fn straight(at: [f64; 3]) -> Vertex {
    Vertex { at, bulge: 0.0 }
}

/// A line made from coded shots.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The bare code (`EP`), the name of the line.
    pub name: String,
    /// The field code with its string number (`EP01`).
    pub code: String,
    pub layer: String,
    /// The shots' point numbers, in order.
    pub points: Vec<u32>,
    pub vertices: Vec<Vertex>,
    pub closed: bool,
    /// How the line was drawn when a rule or control made its shape
    /// (empty for a plain line).
    pub note: String,
    /// The shots' comments, each once.
    pub comments: Vec<String>,
    /// How the code draws (empty for a code not in the table).
    pub style: Style,
}

/// A shot that stays a point: a point code, or a line code with one shot.
#[derive(Debug, Clone, PartialEq)]
pub struct PointResult {
    pub number: u32,
    pub code: String,
    pub layer: String,
    /// How the code draws: its symbol (empty for a code not in the table).
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    /// The point number to look for in the field file.
    pub point: u32,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Linework {
    pub lines: Vec<Line>,
    pub points: Vec<PointResult>,
    pub warnings: Vec<Warning>,
}

/// Shots of one code and string number, in order, with their controls.
struct Group {
    name: String,
    code: String,
    layer: String,
    rule: Rule,
    style: Style,
    shots: Vec<(u32, [f64; 3], Vec<(Control, Option<f64>)>)>,
    comments: Vec<String>,
}

/// One line of a group, before its rule is applied: the shots, and the
/// shape a control code gave it.
struct Piece {
    shots: Vec<(u32, [f64; 3])>,
    shape: Option<(Vec<Vertex>, bool, String)>,
}

/// The lines and points of `shots` by `table`.
pub fn process(shots: &[Shot], table: &CodeTable) -> Linework {
    let mut ordered: Vec<&Shot> = shots.iter().collect();
    ordered.sort_by_key(|s| (s.order.is_none(), s.order, s.number));
    let mut out = Linework::default();
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for s in ordered {
        let d = split_description(s.description.as_deref().unwrap_or(""), table);
        if d.code.is_empty() {
            out.warnings.push(Warning {
                point: s.number,
                message: format!("no code; left as a point on {}", table.unknown_layer),
            });
            out.points.push(PointResult {
                number: s.number,
                code: String::new(),
                layer: table.unknown_layer.clone(),
                style: Style::default(),
            });
            continue;
        }
        let (name, layer, kind, rule, style) = match table.split(&d.code) {
            Some((def, _)) => (
                def.code.clone(),
                def.layer.clone(),
                def.kind,
                def.rule,
                def.style.clone(),
            ),
            None => {
                out.warnings.push(Warning {
                    point: s.number,
                    message: format!(
                        "code {} is not in the code table; drawn on {}",
                        d.code, table.unknown_layer
                    ),
                });
                let letters: String = d
                    .code
                    .chars()
                    .take_while(char::is_ascii_alphabetic)
                    .collect();
                let name = if letters.is_empty() {
                    d.code.clone()
                } else {
                    letters
                };
                (
                    name.to_ascii_uppercase(),
                    table.unknown_layer.clone(),
                    Kind::Line,
                    Rule::Open,
                    Style::default(),
                )
            }
        };
        if kind == Kind::Point {
            out.points.push(PointResult {
                number: s.number,
                code: d.code.clone(),
                layer,
                style,
            });
            continue;
        }
        let key = d.code.to_ascii_uppercase();
        let g = *index.entry(key.clone()).or_insert_with(|| {
            groups.push(Group {
                name,
                code: key,
                layer,
                rule,
                style,
                shots: Vec::new(),
                comments: Vec::new(),
            });
            groups.len() - 1
        });
        let group = &mut groups[g];
        group.shots.push((s.number, s.at, d.controls));
        if !d.comment.is_empty() && !group.comments.contains(&d.comment) {
            group.comments.push(d.comment);
        }
    }
    for group in groups {
        for piece in pieces(&group, &mut out.warnings) {
            finish(&group, piece, &mut out);
        }
    }
    out
}

/// The group's lines as its control codes split and shape them.
fn pieces(g: &Group, warnings: &mut Vec<Warning>) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut cur: Vec<(u32, [f64; 3])> = Vec::new();
    // Arc runs of `cur`: (tangent, first index, last index).
    let mut arcs: Vec<(bool, usize, usize)> = Vec::new();
    let mut open_arc: Option<(bool, usize)> = None;
    let mut warn = |point: u32, message: String| {
        warnings.push(Warning {
            point,
            message: format!("{}: {message}", g.code),
        })
    };
    let flush = |cur: &mut Vec<(u32, [f64; 3])>,
                 arcs: &mut Vec<(bool, usize, usize)>,
                 out: &mut Vec<Piece>,
                 warn: &mut dyn FnMut(u32, String)| {
        if cur.is_empty() {
            return;
        }
        let shape = (!arcs.is_empty()).then(|| {
            (
                with_arcs(cur, arcs, warn),
                false,
                "line with arcs".to_string(),
            )
        });
        out.push(Piece {
            shots: std::mem::take(cur),
            shape,
        });
        arcs.clear();
    };
    let shots = &g.shots;
    let mut i = 0;
    while i < shots.len() {
        let (number, at, controls) = &shots[i];
        let has = |c: Control| controls.iter().any(|(k, _)| *k == c);
        let value = |c: Control| controls.iter().find(|(k, _)| *k == c).and_then(|(_, v)| *v);
        let plain = |range: std::ops::Range<usize>| {
            shots[range]
                .iter()
                .map(|(n, p, _)| (*n, *p))
                .collect::<Vec<_>>()
        };
        if has(Control::CircleEdge) {
            flush(&mut cur, &mut arcs, &mut out, &mut warn);
            open_arc = None;
            let three = plain(i..(i + 3).min(shots.len()));
            let circle = (three.len() == 3)
                .then(|| circle3(three[0].1, three[1].1, three[2].1))
                .flatten();
            match circle {
                Some((_, r, tilt, ring)) => out.push(Piece {
                    shape: Some((
                        ring.into_iter().map(straight).collect(),
                        true,
                        format!(
                            "circle from 3 edge shots, diameter {:.3}, tilt {:.1}°",
                            2.0 * r,
                            tilt
                        ),
                    )),
                    shots: three.clone(),
                }),
                None => {
                    warn(
                        *number,
                        "a circle needs 3 shots on its edge, not in line; drawn as a line".into(),
                    );
                    out.push(Piece {
                        shots: three.clone(),
                        shape: None,
                    });
                }
            }
            i += three.len();
            continue;
        }
        if has(Control::CircleCentre) {
            flush(&mut cur, &mut arcs, &mut out, &mut warn);
            open_arc = None;
            if let Some(r) = value(Control::CircleCentre)
                .map(f64::abs)
                .filter(|r| *r > 0.0)
            {
                out.push(Piece {
                    shots: plain(i..i + 1),
                    shape: Some((
                        plan_circle(*at, r, at[2], 0.0),
                        true,
                        format!("circle from centre and radius {r:.3}"),
                    )),
                });
                i += 1;
                continue;
            }
            if let Some((_, edge, _)) = shots.get(i + 1) {
                let r = (edge[0] - at[0]).hypot(edge[1] - at[1]);
                if r > 0.0 {
                    let start = (edge[1] - at[1]).atan2(edge[0] - at[0]);
                    out.push(Piece {
                        shots: plain(i..i + 2),
                        shape: Some((
                            plan_circle(*at, r, edge[2], start),
                            true,
                            format!("circle from centre and edge shot, diameter {:.3}", 2.0 * r),
                        )),
                    });
                    i += 2;
                    continue;
                }
            }
            warn(
                *number,
                "a circle centre needs a radius or an edge shot; kept as a shot".into(),
            );
            out.push(Piece {
                shots: plain(i..i + 1),
                shape: None,
            });
            i += 1;
            continue;
        }
        if has(Control::Rectangle) {
            flush(&mut cur, &mut arcs, &mut out, &mut warn);
            open_arc = None;
            let width = value(Control::Rectangle);
            let need = if width.is_some() { 2 } else { 3 };
            let sh = plain(i..(i + need).min(shots.len()));
            let side = sh
                .get(1)
                .map(|b| (b.1[0] - sh[0].1[0]).hypot(b.1[1] - sh[0].1[1]))
                .unwrap_or(0.0);
            if sh.len() < need || side <= 0.0 {
                warn(
                    *number,
                    format!("a rectangle needs {need} shots; drawn as a line"),
                );
                i += sh.len();
                out.push(Piece {
                    shots: sh,
                    shape: None,
                });
                continue;
            }
            let (a, b) = (sh[0].1, sh[1].1);
            let (rx, ry) = ((b[1] - a[1]) / side, -(b[0] - a[0]) / side); // right of a→b
            let (w, zc, za) = match width {
                Some(w) => (w, b[2], a[2]),
                None => {
                    let c = sh[2].1;
                    ((c[0] - a[0]) * rx + (c[1] - a[1]) * ry, c[2], c[2])
                }
            };
            let ring = [
                a,
                b,
                [b[0] + w * rx, b[1] + w * ry, zc],
                [a[0] + w * rx, a[1] + w * ry, za],
            ];
            out.push(Piece {
                shape: Some((
                    ring.into_iter().map(straight).collect(),
                    true,
                    format!("rectangle {side:.3} x {:.3}", w.abs()),
                )),
                shots: sh,
            });
            i += need;
            continue;
        }
        if has(Control::Start) && !cur.is_empty() {
            flush(&mut cur, &mut arcs, &mut out, &mut warn);
            open_arc = None;
        }
        cur.push((*number, *at));
        let last = cur.len() - 1;
        for (start, end, tangent) in [
            (Control::ArcStart, Control::ArcEnd, false),
            (Control::TangentArcStart, Control::TangentArcEnd, true),
        ] {
            if has(end) {
                match open_arc {
                    Some((t, first)) if t == tangent => {
                        arcs.push((tangent, first, last));
                        open_arc = None;
                    }
                    _ => warn(*number, "an arc end without its start; ignored".into()),
                }
            }
            if has(start) {
                open_arc = Some((tangent, last));
            }
        }
        if has(Control::Close) {
            if cur.len() >= 3 {
                let vertices = if arcs.is_empty() {
                    cur.iter().map(|s| straight(s.1)).collect()
                } else {
                    with_arcs(&cur, &arcs, &mut warn)
                };
                out.push(Piece {
                    shots: std::mem::take(&mut cur),
                    shape: Some((vertices, true, "closed by a control code".into())),
                });
                arcs.clear();
            } else {
                warn(*number, "close needs at least 3 shots; drawn open".into());
                flush(&mut cur, &mut arcs, &mut out, &mut warn);
            }
            open_arc = None;
        } else if has(Control::End) {
            flush(&mut cur, &mut arcs, &mut out, &mut warn);
            open_arc = None;
        }
        i += 1;
    }
    if let Some((_, first)) = open_arc {
        warn(
            cur[first].0,
            "an arc start without its end; drawn straight".into(),
        );
    }
    flush(&mut cur, &mut arcs, &mut out, &mut warn);
    out
}

/// A line's vertices with its arc runs as arcs: a 3-point arc through the
/// run's first, middle and last shots, a tangent arc from its first shot
/// to its last. The shots inside a run are not vertices. A run that gives
/// no arc stays straight, with a warning.
fn with_arcs(
    shots: &[(u32, [f64; 3])],
    arcs: &[(bool, usize, usize)],
    warn: &mut dyn FnMut(u32, String),
) -> Vec<Vertex> {
    let p: Vec<[f64; 3]> = shots.iter().map(|s| s.1).collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut runs = arcs.to_vec();
    runs.sort_by_key(|r| r.1);
    for (tangent, i0, i1) in runs {
        if i0 < i {
            continue;
        }
        out.extend(p[i..i0].iter().copied().map(straight));
        let arc = if tangent {
            (i0 >= 1)
                .then(|| tangent_bulge(p[i0 - 1], p[i0], p[i1]))
                .flatten()
                .map(|b| {
                    vec![Vertex {
                        at: p[i0],
                        bulge: b,
                    }]
                })
        } else {
            let mid = (i0 + i1) / 2;
            (i1 >= i0 + 2)
                .then(|| arc3_bulges(p[i0], p[mid], p[i1]))
                .flatten()
                .map(|(b1, b2)| {
                    vec![
                        Vertex {
                            at: p[i0],
                            bulge: b1,
                        },
                        Vertex {
                            at: p[mid],
                            bulge: b2,
                        },
                    ]
                })
        };
        match arc {
            Some(v) => out.extend(v),
            None => {
                warn(
                    shots[i0].0,
                    "the arc could not be computed; drawn straight".into(),
                );
                out.extend(p[i0..i1].iter().copied().map(straight));
            }
        }
        i = i1;
    }
    out.extend(p[i..].iter().copied().map(straight));
    out
}

/// Bulges of the arc from `a` through `b` to `c` (plan), for `a`→`b` and
/// `b`→`c`; `None` when the three are in line.
fn arc3_bulges(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<(f64, f64)> {
    // Local to `a`: survey coordinates (a northing of 6 000 000 m) would
    // otherwise swamp both the in-line test and the centre.
    let o = a;
    let [a, b, c] = [a, b, c].map(|p| [p[0] - o[0], p[1] - o[1], p[2]]);
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    let scale = [a, b, c]
        .iter()
        .flat_map(|p| [p[0].abs(), p[1].abs()])
        .fold(1.0, f64::max);
    if d.abs() < 1e-9 * scale * scale.max(1.0) {
        return None;
    }
    let sq = |p: [f64; 3]| p[0] * p[0] + p[1] * p[1];
    let ux = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let uy = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    let ang = |p: [f64; 3]| (p[1] - uy).atan2(p[0] - ux);
    // Anticlockwise when the path turns left.
    let left = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0;
    let sweep = |from: f64, to: f64| {
        if left {
            (to - from).rem_euclid(2.0 * PI)
        } else {
            -(from - to).rem_euclid(2.0 * PI)
        }
    };
    Some((
        (sweep(ang(a), ang(b)) / 4.0).tan(),
        (sweep(ang(b), ang(c)) / 4.0).tan(),
    ))
}

/// Bulge of the arc from `a` to `c` leaving `a` along `prev`→`a`; `None`
/// when `c` is straight ahead or behind.
fn tangent_bulge(prev: [f64; 3], a: [f64; 3], c: [f64; 3]) -> Option<f64> {
    let t = (a[0] - prev[0], a[1] - prev[1]);
    let ch = (c[0] - a[0], c[1] - a[1]);
    let (lt, lc) = (t.0.hypot(t.1), ch.0.hypot(ch.1));
    if lt < 1e-9 || lc < 1e-9 {
        return None;
    }
    let cross = (t.0 * ch.1 - t.1 * ch.0) / (lt * lc);
    if cross.abs() < 1e-6 {
        return None;
    }
    // The sweep is twice the angle from the tangent to the chord.
    let half = cross.atan2((t.0 * ch.0 + t.1 * ch.1) / (lt * lc));
    Some((half / 2.0).tan())
}

/// A plan circle of radius `r` round `c` at elevation `z`, from angle
/// `start`: two half-circle vertices.
fn plan_circle(c: [f64; 3], r: f64, z: f64, start: f64) -> Vec<Vertex> {
    let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin(), z];
    vec![
        Vertex {
            at: at(start),
            bulge: 1.0,
        },
        Vertex {
            at: at(start + PI),
            bulge: 1.0,
        },
    ]
}

/// The 3D circle through 3 points: centre, radius, tilt from level in
/// degrees, and [`CIRCLE_SEGMENTS`] points round it starting at `a`.
/// `None` when the points are in line.
pub fn circle3(
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
) -> Option<([f64; 3], f64, f64, Vec<[f64; 3]>)> {
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let cross = |p: [f64; 3], q: [f64; 3]| {
        [
            p[1] * q[2] - p[2] * q[1],
            p[2] * q[0] - p[0] * q[2],
            p[0] * q[1] - p[1] * q[0],
        ]
    };
    let mul = |p: [f64; 3], k: f64| [p[0] * k, p[1] * k, p[2] * k];
    let (u, v) = (sub(a, c), sub(b, c));
    let n = cross(u, v);
    let d = 2.0 * dot(n, n);
    if d < 1e-12 * dot(u, u).max(1.0) * dot(v, v).max(1.0) {
        return None;
    }
    let w = sub(mul(v, dot(u, u)), mul(u, dot(v, v)));
    let off = mul(cross(w, n), 1.0 / d);
    let centre = [c[0] + off[0], c[1] + off[1], c[2] + off[2]];
    let r = dot(sub(a, centre), sub(a, centre)).sqrt();
    let nn = mul(n, 1.0 / dot(n, n).sqrt());
    let e1 = mul(sub(a, centre), 1.0 / r);
    let e2 = cross(nn, e1);
    let ring = (0..CIRCLE_SEGMENTS)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / CIRCLE_SEGMENTS as f64;
            let (cs, sn) = (r * t.cos(), r * t.sin());
            [
                centre[0] + e1[0] * cs + e2[0] * sn,
                centre[1] + e1[1] * cs + e2[1] * sn,
                centre[2] + e1[2] * cs + e2[2] * sn,
            ]
        })
        .collect();
    Some((centre, r, nn[2].abs().min(1.0).acos().to_degrees(), ring))
}

/// The plan angle at `b` between `b`→`a` and `b`→`c`, in degrees.
pub fn corner_angle(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let (v1, v2) = ((a[0] - b[0], a[1] - b[1]), (c[0] - b[0], c[1] - b[1]));
    let l = v1.0.hypot(v1.1) * v2.0.hypot(v2.1);
    if l < 1e-12 {
        return 0.0;
    }
    ((v1.0 * v2.0 + v1.1 * v2.1) / l)
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

/// A piece as a line (its rule applied), or a point with a warning when it
/// has one shot.
fn finish(g: &Group, piece: Piece, out: &mut Linework) {
    let first = piece.shots[0].0;
    let mut line = Line {
        name: g.name.clone(),
        code: g.code.clone(),
        layer: g.layer.clone(),
        points: piece.shots.iter().map(|s| s.0).collect(),
        vertices: piece.shots.iter().map(|s| straight(s.1)).collect(),
        closed: g.rule == Rule::Closed,
        note: String::new(),
        comments: g.comments.clone(),
        style: g.style.clone(),
    };
    let warn = |out: &mut Linework, message: String| {
        out.warnings.push(Warning {
            point: first,
            message: format!("{}: {message}", g.code),
        })
    };
    if let Some((vertices, closed, note)) = piece.shape {
        line.vertices = vertices;
        line.closed = closed;
        line.note = note;
    } else if piece.shots.len() < 2 {
        warn(out, "a line code with one shot; kept as a point".into());
        out.points.push(PointResult {
            number: first,
            code: g.code.clone(),
            layer: g.layer.clone(),
            style: g.style.clone(),
        });
        return;
    } else if g.rule == Rule::Closed {
        let p: Vec<[f64; 3]> = piece.shots.iter().map(|s| s.1).collect();
        if p.len() == 3 {
            let angle = corner_angle(p[0], p[1], p[2]);
            if (angle - 90.0).abs() <= RECTANGLE_TOLERANCE_DEG {
                let d = [
                    p[0][0] + p[2][0] - p[1][0],
                    p[0][1] + p[2][1] - p[1][1],
                    p[0][2] + p[2][2] - p[1][2],
                ];
                line.vertices.push(straight(d));
                line.note =
                    format!("rectangle from 3 shots (corner {angle:.1}°), 4th corner added");
            } else if let Some((_, r, tilt, ring)) = circle3(p[0], p[1], p[2]) {
                line.vertices = ring.into_iter().map(straight).collect();
                line.note = format!(
                    "3D circle through 3 shots, diameter {:.3}, tilt {tilt:.1}°",
                    2.0 * r
                );
            }
        } else if p.len() == 2 {
            warn(out, "a closed outline with only 2 shots; drawn open".into());
            line.closed = false;
        }
    }
    if g.rule == Rule::TwoPoint && piece.shots.len() > 2 {
        warn(
            out,
            format!("a two-point code with {} shots", piece.shots.len()),
        );
    }
    out.lines.push(line);
}

/// The line's points with each arc as chords of at most `step_deg`
/// degrees (a closed line does not repeat its first point).
pub fn densify(vertices: &[Vertex], closed: bool, step_deg: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let n = vertices.len();
    for (k, v) in vertices.iter().enumerate() {
        out.push(v.at);
        let next = match vertices.get(k + 1) {
            Some(q) => q.at,
            None if closed && n > 1 => vertices[0].at,
            None => break,
        };
        if v.bulge.abs() < 1e-12 {
            continue;
        }
        let (p, q) = (v.at, next);
        let sweep = 4.0 * v.bulge.atan();
        let chord = (q[0] - p[0]).hypot(q[1] - p[1]);
        if chord < 1e-12 {
            continue;
        }
        let (mx, my) = ((p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0);
        let (nx, ny) = (-(q[1] - p[1]) / chord, (q[0] - p[0]) / chord); // left of p→q
        let h = chord / 2.0 * (1.0 - v.bulge * v.bulge) / (2.0 * v.bulge);
        let (cx, cy) = (mx + nx * h, my + ny * h);
        let r = (p[0] - cx).hypot(p[1] - cy);
        let a0 = (p[1] - cy).atan2(p[0] - cx);
        // A quarter circle can come out a hair over 90° (tan and atan round
        // differently in each C math library), and ceil would then add a
        // chord on one platform only.
        let steps = ((sweep.abs().to_degrees() / step_deg - 1e-9).ceil() as usize).max(2);
        for s in 1..steps {
            let f = s as f64 / steps as f64;
            let a = a0 + sweep * f;
            out.push([cx + r * a.cos(), cy + r * a.sin(), p[2] + (q[2] - p[2]) * f]);
        }
    }
    out
}

/// What the lines are written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Output {
    /// 3D polylines, arcs as chords: they open everywhere.
    #[default]
    Polylines,
    /// Survey figures of the drawing's survey database.
    Figures,
    /// Feature lines on a site, arcs kept.
    FeatureLines,
}

impl Output {
    /// The output a keyword names (`POLYLINES`, `FIGURES`, `FEATURELINES`,
    /// any case, or the start of one).
    pub fn parse(word: &str) -> Option<Output> {
        let w = word.trim().to_ascii_uppercase();
        if w.is_empty() {
            return None;
        }
        [
            ("POLYLINES", Output::Polylines),
            ("FIGURES", Output::Figures),
            ("FEATURELINES", Output::FeatureLines),
        ]
        .into_iter()
        .find(|(name, _)| name.starts_with(&w))
        .map(|(_, o)| o)
    }

    /// The keyword of the output, as `parse` reads it and the settings keep it.
    pub fn keyword(self) -> &'static str {
        match self {
            Output::Polylines => "POLYLINES",
            Output::Figures => "FIGURES",
            Output::FeatureLines => "FEATURELINES",
        }
    }
}

fn same_plan(a: [f64; 3], b: [f64; 3]) -> bool {
    a[0] == b[0] && a[1] == b[1]
}

/// The vertices of `line` as a feature line takes them: each with the
/// bulge of the segment that starts there, the first again at the end of a
/// closed line, the last without a bulge. A vertex at the plan position of
/// the one before it is left out (a feature line's points are apart in
/// plan; the first of the two keeps its elevation, the second's arc goes
/// on): the second value counts them.
pub fn path_vertices(line: &Line) -> (Vec<Vertex>, usize) {
    let mut out: Vec<Vertex> = Vec::with_capacity(line.vertices.len() + 1);
    let mut dropped = 0;
    for v in &line.vertices {
        match out.last_mut() {
            Some(last) if same_plan(last.at, v.at) => {
                last.bulge = v.bulge;
                dropped += 1;
            }
            _ => out.push(*v),
        }
    }
    if line.closed && out.len() >= 2 {
        if out.len() > 2 && same_plan(out[0].at, out[out.len() - 1].at) {
            out.pop();
            dropped += 1;
        }
        let first = out[0].at;
        out.push(straight(first));
    }
    if let Some(last) = out.last_mut() {
        last.bulge = 0.0;
    }
    (out, dropped)
}

/// The plan shape of a survey figure, as the drawing's survey database
/// keeps one.
#[derive(Debug, Clone, PartialEq)]
pub enum Figure {
    /// A closed straight figure over three or more vertices.
    Straight(Vec<[f64; 2]>),
    /// A closed figure over three PIs with one arc, from the second PI to
    /// the third (its bulge).
    Curved([[f64; 2]; 3], f64),
}

/// The survey figure `line` makes, or why it makes none: the survey
/// figures written today are closed and flat, straight or three PIs with
/// one arc.
pub fn figure(line: &Line) -> Result<Figure, String> {
    if !line.closed {
        return Err("an open line is not written as a survey figure yet".into());
    }
    let (mut v, _) = path_vertices(line);
    v.pop(); // the closing repeat of the first vertex
    let plan = |v: &Vertex| [v.at[0], v.at[1]];
    let arcs: Vec<usize> = (0..v.len()).filter(|k| v[*k].bulge != 0.0).collect();
    match (v.len(), arcs.as_slice()) {
        (n, []) if n >= 3 => Ok(Figure::Straight(v.iter().map(plan).collect())),
        (3, [k]) => {
            // Turn the ring so the arc leaves the second PI.
            let at = |i: usize| &v[(k + 2 + i) % 3];
            Ok(Figure::Curved([plan(at(0)), plan(at(1)), plan(at(2))], v[*k].bulge))
        }
        (n, []) => Err(format!("a survey figure needs 3 or more points, not {n}")),
        _ => Err(
            "a survey figure with arcs is written only as 3 points with one arc; this line has more"
                .into(),
        ),
    }
}

/// `base`, or `base (2)`, `base (3)` … when that name is taken (case
/// ignored); the name returned is taken from then on.
pub fn unique_name(base: &str, taken: &mut std::collections::HashSet<String>) -> String {
    if taken.insert(base.to_uppercase()) {
        return base.to_string();
    }
    (2..)
        .map(|k| format!("{base} ({k})"))
        .find(|name| taken.insert(name.to_uppercase()))
        .expect("a free name")
}

/// The report: lines and points per layer, then every warning with its
/// point number.
pub fn report(work: &Linework) -> Vec<String> {
    let mut layers: Vec<(String, usize, usize)> = Vec::new();
    let mut count = |layer: &str, line: bool| {
        let k = match layers.iter().position(|l| l.0 == layer) {
            Some(k) => k,
            None => {
                layers.push((layer.to_string(), 0, 0));
                layers.len() - 1
            }
        };
        if line {
            layers[k].1 += 1;
        } else {
            layers[k].2 += 1;
        }
    };
    work.lines.iter().for_each(|l| count(&l.layer, true));
    work.points.iter().for_each(|p| count(&p.layer, false));
    layers.sort();
    let mut out: Vec<String> = layers
        .into_iter()
        .map(|(layer, lines, points)| format!("{layer}: {lines} line(s), {points} point(s)"))
        .collect();
    out.extend(
        work.warnings
            .iter()
            .map(|w| format!("Point {}: {}", w.point, w.message)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "\
code,type,layer,rule,description
# a comment line
EP,line,ROAD-EDGE,,Edge of pavement
TK,line,KERB,open,Top of kerb
PIT,line,PIT,closed,Pit outline
GATE,line,FENCE,two-point,Gate
SP,line,SERVICE,open,Service pipe
SPOT,point,SPOT-HEIGHTS,,\"Spot height, ground\"
TREE,point,VEGETATION,,Tree
B,control,,start,Begin
E,control,,end,End
CLO,control,,close,Close
BC,control,,arc-start,
EC,control,,arc-end,
BT,control,,tangent-arc-start,
ET,control,,tangent-arc-end,
CIR3,control,,circle-edge,
CIRC,control,,circle-centre,
RECT,control,,rectangle,
,unknown,NOT-IN-TABLE,,
";

    fn table() -> CodeTable {
        CodeTable::parse(TABLE).unwrap()
    }

    fn shot(number: u32, x: f64, y: f64, z: f64, d: &str) -> Shot {
        Shot {
            number,
            at: [x, y, z],
            description: Some(d.to_string()),
            order: None,
        }
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    #[test]
    fn table_rows_and_errors() {
        let t = table();
        assert_eq!(t.codes.len(), 7);
        assert_eq!(
            t.codes[0],
            CodeDef {
                code: "EP".into(),
                kind: Kind::Line,
                layer: "ROAD-EDGE".into(),
                rule: Rule::Open,
                description: "Edge of pavement".into(),
                style: Style::default(),
            }
        );
        assert_eq!(t.codes[2].rule, Rule::Closed);
        assert_eq!(t.codes[3].rule, Rule::TwoPoint);
        assert_eq!(
            t.codes[5].description, "Spot height, ground",
            "a quoted field keeps its comma"
        );
        assert_eq!(t.controls.len(), 10);
        assert_eq!(t.unknown_layer, "NOT-IN-TABLE");
        assert!(CodeTable::parse("EP,arc,L,,")
            .unwrap_err()
            .starts_with("line 1:"));
        assert!(CodeTable::parse("code,type\nEP,line,L,wavy,")
            .unwrap_err()
            .contains("line 2"));
        assert!(CodeTable::parse("X,control,,sideways,").is_err());
        assert!(CodeTable::parse("EP,line,L,,\nep,line,M,,")
            .unwrap_err()
            .contains("twice"));
        assert_eq!(CodeTable::parse("").unwrap().unknown_layer, UNKNOWN_LAYER);
    }

    #[test]
    fn longest_code_wins_and_the_rest_is_the_string_number() {
        let t = table();
        let (def, rest) = t.split("SPOT").unwrap();
        assert_eq!((def.code.as_str(), rest), ("SPOT", ""));
        let (def, rest) = t.split("sp01").unwrap();
        assert_eq!((def.code.as_str(), rest), ("SP", "01"));
        let (def, rest) = t.split("EP12").unwrap();
        assert_eq!((def.code.as_str(), rest), ("EP", "12"));
        assert!(t.split("XY1").is_none());
    }

    #[test]
    fn description_code_controls_and_comment() {
        let t = table();
        let d = split_description("EP01 B kerb drop", &t);
        assert_eq!(
            d,
            Description {
                code: "EP01".into(),
                controls: vec![(Control::Start, None)],
                comment: "kerb drop".into()
            }
        );
        let d = split_description("PIT1 CIRC 0.6 lid", &t);
        assert_eq!(d.controls, vec![(Control::CircleCentre, Some(0.6))]);
        assert_eq!(d.comment, "lid");
        let d = split_description("EP01 50 PVC", &t);
        assert!(d.controls.is_empty());
        assert_eq!(d.comment, "50 PVC");
        let d = split_description("EP01 brick B", &t);
        assert!(
            d.controls.is_empty(),
            "control words come straight after the code"
        );
        assert_eq!(split_description("", &t).code, "");
    }

    #[test]
    fn joins_by_code_and_string_number_in_order_across_interleaved_codes() {
        let shots = vec![
            shot(1, 0.0, 0.0, 1.0, "EP01"),
            shot(2, 0.0, 5.0, 1.0, "EP02"),
            shot(3, 10.0, 0.0, 1.1, "EP01"),
            shot(4, 3.0, 3.0, 1.0, "TREE"),
            shot(5, 10.0, 5.0, 1.1, "EP02 lip"),
            shot(6, 20.0, 0.0, 1.2, "ep01"),
        ];
        let w = process(&shots, &table());
        assert_eq!(w.lines.len(), 2);
        assert_eq!(
            w.lines[0].points,
            vec![1, 3, 6],
            "EP01 joins whatever is between"
        );
        assert_eq!(w.lines[0].name, "EP");
        assert_eq!(w.lines[0].code, "EP01");
        assert_eq!(w.lines[0].layer, "ROAD-EDGE");
        assert_eq!(w.lines[1].points, vec![2, 5], "EP02 never joins EP01");
        assert_eq!(w.lines[1].comments, vec!["lip".to_string()]);
        assert_eq!(
            w.points,
            vec![PointResult {
                number: 4,
                code: "TREE".into(),
                layer: "VEGETATION".into(),
                style: Style::default()
            }]
        );
        assert!(w.warnings.is_empty());
    }

    #[test]
    fn import_order_where_known_otherwise_point_number() {
        let mut shots = vec![
            shot(30, 2.0, 0.0, 0.0, "EP1"),
            shot(10, 0.0, 0.0, 0.0, "EP1"),
            shot(20, 1.0, 0.0, 0.0, "EP1"),
        ];
        assert_eq!(process(&shots, &table()).lines[0].points, vec![10, 20, 30]);
        for (k, s) in shots.iter_mut().enumerate() {
            s.order = Some(k);
        }
        assert_eq!(process(&shots, &table()).lines[0].points, vec![30, 10, 20]);
    }

    #[test]
    fn unknown_codes_go_to_the_unknown_layer_and_are_listed() {
        let shots = vec![
            shot(1, 0.0, 0.0, 0.0, "XY1"),
            shot(2, 1.0, 0.0, 0.0, "XY1"),
            shot(3, 2.0, 0.0, 0.0, ""),
        ];
        let w = process(&shots, &table());
        assert_eq!(w.lines.len(), 1);
        assert_eq!(
            (w.lines[0].name.as_str(), w.lines[0].layer.as_str()),
            ("XY", "NOT-IN-TABLE")
        );
        assert_eq!(
            w.points,
            vec![PointResult {
                number: 3,
                code: String::new(),
                layer: "NOT-IN-TABLE".into(),
                style: Style::default()
            }]
        );
        let listed: Vec<u32> = w.warnings.iter().map(|w| w.point).collect();
        assert_eq!(listed, vec![1, 2, 3]);
        assert!(w.warnings[0].message.contains("XY1"));
    }

    #[test]
    fn a_line_code_with_one_shot_stays_a_point() {
        let w = process(&[shot(7, 0.0, 0.0, 0.0, "TK03")], &table());
        assert!(w.lines.is_empty());
        assert_eq!(
            w.points,
            vec![PointResult {
                number: 7,
                code: "TK03".into(),
                layer: "KERB".into(),
                style: Style::default()
            }]
        );
        assert_eq!(w.warnings[0].point, 7);
        assert!(w.warnings[0].message.contains("one shot"));
    }

    #[test]
    fn closed_three_shots_make_a_rectangle_near_90_degrees() {
        let shots = vec![
            shot(1, 0.0, 0.0, 5.0, "PIT1"),
            shot(2, 2.0, 0.0, 5.0, "PIT1"),
            shot(3, 2.1, 1.0, 5.0, "PIT1"),
        ];
        let w = process(&shots, &table());
        let l = &w.lines[0];
        assert!(l.closed);
        assert_eq!(l.vertices.len(), 4);
        assert!(
            close(l.vertices[3].at, [0.1, 1.0, 5.0]),
            "the 4th corner is a + c - b"
        );
        assert!(l.note.starts_with("rectangle"));
    }

    #[test]
    fn closed_three_shots_otherwise_make_a_3d_circle() {
        // Corner at shot 2 is 63°: a round lid (not a diameter, or Thales makes it 90°).
        let shots = vec![
            shot(1, 1.0, 0.0, 2.0, "PIT1"),
            shot(2, 0.0, 1.0, 2.0, "PIT1"),
            shot(3, -0.6, -0.8, 2.0, "PIT1"),
        ];
        let w = process(&shots, &table());
        let l = &w.lines[0];
        assert!(l.closed);
        assert_eq!(l.vertices.len(), CIRCLE_SEGMENTS);
        for v in &l.vertices {
            assert!((v.at[0].hypot(v.at[1]) - 1.0).abs() < 1e-9 && (v.at[2] - 2.0).abs() < 1e-9);
        }
        assert!(l.note.contains("diameter 2.000"));
        // A tilted circle stays through its shots.
        let (c, r, tilt, ring) =
            circle3([1.0, 0.0, 0.0], [0.0, 1.0, 1.0], [-1.0, 0.0, 0.0]).unwrap();
        assert!(close(ring[0], [1.0, 0.0, 0.0]));
        assert!(tilt > 1.0);
        let on = |p: [f64; 3]| {
            ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()
        };
        assert!((on([0.0, 1.0, 1.0]) - r).abs() < 1e-9);
        assert!(circle3([0.0; 3], [1.0, 1.0, 1.0], [2.0, 2.0, 2.0]).is_none());
    }

    #[test]
    fn closed_four_or_more_shots_make_a_polygon_and_two_shots_warn() {
        let shots: Vec<Shot> = [(0.0, 0.0), (3.0, 0.0), (3.0, 2.0), (1.0, 3.0), (0.0, 2.0)]
            .iter()
            .enumerate()
            .map(|(k, p)| shot(k as u32 + 1, p.0, p.1, 0.0, "PIT2"))
            .collect();
        let w = process(&shots, &table());
        assert!(w.lines[0].closed);
        assert_eq!(w.lines[0].vertices.len(), 5);
        let w = process(
            &[
                shot(1, 0.0, 0.0, 0.0, "PIT3"),
                shot(2, 1.0, 0.0, 0.0, "PIT3"),
            ],
            &table(),
        );
        assert!(!w.lines[0].closed);
        assert_eq!(w.warnings[0].point, 1);
    }

    #[test]
    fn two_point_codes_warn_with_more_shots() {
        let w = process(
            &[
                shot(1, 0.0, 0.0, 0.0, "GATE1"),
                shot(2, 1.0, 0.0, 0.0, "GATE1"),
            ],
            &table(),
        );
        assert!(w.warnings.is_empty());
        let w = process(
            &[
                shot(1, 0.0, 0.0, 0.0, "GATE1"),
                shot(2, 1.0, 0.0, 0.0, "GATE1"),
                shot(3, 2.0, 0.0, 0.0, "GATE1"),
            ],
            &table(),
        );
        assert_eq!(w.lines.len(), 1);
        assert_eq!(w.warnings[0].point, 1);
        assert!(w.warnings[0].message.contains("3 shots"));
    }

    #[test]
    fn start_and_end_split_a_string() {
        let shots = vec![
            shot(1, 0.0, 0.0, 0.0, "TK1"),
            shot(2, 1.0, 0.0, 0.0, "TK1"),
            shot(3, 5.0, 0.0, 0.0, "TK1 B"),
            shot(4, 6.0, 0.0, 0.0, "TK1 E"),
            shot(5, 9.0, 0.0, 0.0, "TK1"),
            shot(6, 10.0, 0.0, 0.0, "TK1"),
        ];
        let w = process(&shots, &table());
        let runs: Vec<Vec<u32>> = w.lines.iter().map(|l| l.points.clone()).collect();
        assert_eq!(runs, vec![vec![1, 2], vec![3, 4], vec![5, 6]]);
        assert!(w.lines.iter().all(|l| l.name == "TK"));
    }

    #[test]
    fn close_control_closes_and_too_few_shots_warn() {
        let shots = vec![
            shot(1, 0.0, 0.0, 0.0, "TK1"),
            shot(2, 1.0, 0.0, 0.0, "TK1"),
            shot(3, 1.0, 1.0, 0.0, "TK1 CLO"),
            shot(4, 5.0, 5.0, 0.0, "TK1"),
            shot(5, 6.0, 5.0, 0.0, "TK1"),
        ];
        let w = process(&shots, &table());
        assert!(w.lines[0].closed && w.lines[0].points == vec![1, 2, 3]);
        assert!(!w.lines[1].closed && w.lines[1].points == vec![4, 5]);
        let w = process(
            &[
                shot(1, 0.0, 0.0, 0.0, "TK1"),
                shot(2, 1.0, 0.0, 0.0, "TK1 CLO"),
            ],
            &table(),
        );
        assert!(!w.lines[0].closed);
        assert_eq!(w.warnings[0].point, 2);
    }

    #[test]
    fn three_point_arc_is_a_true_arc() {
        // A half circle of radius 5 round (5, 0): through (0,0), (5,5), (10,0), turning right.
        let shots = vec![
            shot(1, -3.0, 0.0, 0.0, "EP1"),
            shot(2, 0.0, 0.0, 0.0, "EP1 BC"),
            shot(3, 5.0, 5.0, 0.0, "EP1"),
            shot(4, 10.0, 0.0, 1.0, "EP1 EC"),
            shot(5, 10.0, -3.0, 1.0, "EP1"),
        ];
        let w = process(&shots, &table());
        assert!(w.warnings.is_empty(), "{:?}", w.warnings);
        let v = &w.lines[0].vertices;
        assert_eq!(v.len(), 5);
        assert_eq!(v[0].bulge, 0.0);
        assert!(
            (v[1].bulge + (PI / 8.0).tan()).abs() < 1e-9,
            "a quarter circle clockwise: {}",
            v[1].bulge
        );
        assert!((v[2].bulge + (PI / 8.0).tan()).abs() < 1e-9);
        let pts = densify(v, false, ARC_STEP_DEG);
        for p in &pts[1..pts.len() - 1] {
            assert!(
                ((p[0] - 5.0).hypot(p[1]) - 5.0).abs() < 1e-9,
                "on the arc: {p:?}"
            );
        }
        assert!(close(*pts.last().unwrap(), [10.0, -3.0, 1.0]));
        // The same arc at survey coordinates.
        let far: Vec<Shot> = shots
            .iter()
            .map(|s| Shot {
                at: [s.at[0] + 500_000.0, s.at[1] + 6_000_000.0, s.at[2]],
                ..s.clone()
            })
            .collect();
        let w = process(&far, &table());
        assert!(w.warnings.is_empty(), "{:?}", w.warnings);
        assert!((w.lines[0].vertices[1].bulge + (PI / 8.0).tan()).abs() < 1e-9);
        // In line: drawn straight, with a warning at the arc's first shot.
        let shots = vec![
            shot(1, 0.0, 0.0, 0.0, "EP1 BC"),
            shot(2, 1.0, 0.0, 0.0, "EP1"),
            shot(3, 2.0, 0.0, 0.0, "EP1 EC"),
        ];
        let w = process(&shots, &table());
        assert_eq!(w.lines[0].vertices.len(), 3);
        assert_eq!(w.warnings[0].point, 1);
    }

    #[test]
    fn a_sweep_a_hair_over_whole_chords_adds_no_chord() {
        // 90° plus rounding noise must give the same 18 chords as 90°.
        let bulge = ((90.0_f64 + 1e-12).to_radians() / 4.0).tan();
        let v = [
            Vertex {
                at: [5.0, 0.0, 0.0],
                bulge,
            },
            straight([0.0, 5.0, 0.0]),
        ];
        assert_eq!(densify(&v, false, ARC_STEP_DEG).len(), 2 + 17);
    }

    #[test]
    fn tangent_arc_leaves_along_the_previous_segment() {
        // Heading east at (0,0), the arc to (5,5) is a quarter circle round (0,5), anticlockwise.
        let shots = vec![
            shot(1, -5.0, 0.0, 0.0, "EP1"),
            shot(2, 0.0, 0.0, 0.0, "EP1 BT"),
            shot(3, 5.0, 5.0, 0.0, "EP1 ET"),
        ];
        let w = process(&shots, &table());
        let v = &w.lines[0].vertices;
        assert_eq!(v.len(), 3);
        assert!((v[1].bulge - (PI / 8.0).tan()).abs() < 1e-9);
        let pts = densify(v, false, ARC_STEP_DEG);
        assert_eq!(pts.len(), 2 + 18, "90° in 5° chords");
        assert!(pts[2..]
            .iter()
            .all(|p| ((p[0]).hypot(p[1] - 5.0) - 5.0).abs() < 1e-9));
        // Without a segment before it there is no tangent.
        let w = process(
            &[
                shot(1, 0.0, 0.0, 0.0, "EP1 BT"),
                shot(2, 5.0, 5.0, 0.0, "EP1 ET"),
            ],
            &table(),
        );
        assert_eq!(w.warnings[0].point, 1);
    }

    #[test]
    fn circle_from_three_edge_shots() {
        let shots = vec![
            shot(1, 1.0, 0.0, 0.0, "TK1 CIR3"),
            shot(2, 0.0, 1.0, 0.0, "TK1"),
            shot(3, -1.0, 0.0, 0.0, "TK1"),
            shot(4, 5.0, 0.0, 0.0, "TK1"),
            shot(5, 6.0, 0.0, 0.0, "TK1"),
        ];
        let w = process(&shots, &table());
        assert_eq!(w.lines.len(), 2);
        assert!(w.lines[0].closed && w.lines[0].points == vec![1, 2, 3]);
        assert_eq!(w.lines[0].vertices.len(), CIRCLE_SEGMENTS);
        assert_eq!(w.lines[1].points, vec![4, 5]);
    }

    #[test]
    fn circle_from_centre_with_radius_or_edge_shot() {
        let w = process(&[shot(1, 10.0, 10.0, 3.0, "TK1 CIRC 0.5")], &table());
        let l = &w.lines[0];
        assert!(l.closed && l.points == vec![1]);
        let pts = densify(&l.vertices, true, ARC_STEP_DEG);
        assert_eq!(pts.len(), 72);
        assert!(pts
            .iter()
            .all(|p| ((p[0] - 10.0).hypot(p[1] - 10.0) - 0.5).abs() < 1e-9 && p[2] == 3.0));
        let w = process(
            &[
                shot(1, 0.0, 0.0, 3.0, "TK1 CIRC"),
                shot(2, 0.0, 2.0, 4.0, "TK1"),
            ],
            &table(),
        );
        let l = &w.lines[0];
        assert!(
            close(l.vertices[0].at, [0.0, 2.0, 4.0]),
            "starts at the edge shot, at its level"
        );
        assert!(l.note.contains("diameter 4.000"));
        let w = process(&[shot(9, 0.0, 0.0, 3.0, "TK1 CIRC")], &table());
        assert_eq!(w.warnings[0].point, 9);
    }

    #[test]
    fn rectangle_from_two_shots_and_width_or_three_shots() {
        // a→b heads north; + width is to the right (east).
        let w = process(
            &[
                shot(1, 0.0, 0.0, 1.0, "TK1 RECT 2"),
                shot(2, 0.0, 4.0, 1.0, "TK1"),
            ],
            &table(),
        );
        let v: Vec<[f64; 3]> = w.lines[0].vertices.iter().map(|v| v.at).collect();
        assert!(w.lines[0].closed);
        assert!(close(v[2], [2.0, 4.0, 1.0]) && close(v[3], [2.0, 0.0, 1.0]));
        let w = process(
            &[
                shot(1, 0.0, 0.0, 1.0, "TK1 RECT -2"),
                shot(2, 0.0, 4.0, 1.0, "TK1"),
            ],
            &table(),
        );
        assert!(close(w.lines[0].vertices[2].at, [-2.0, 4.0, 1.0]));
        let w = process(
            &[
                shot(1, 0.0, 0.0, 1.0, "TK1 RECT"),
                shot(2, 0.0, 4.0, 1.0, "TK1"),
                shot(3, -3.0, 2.0, 2.0, "TK1"),
            ],
            &table(),
        );
        let v: Vec<[f64; 3]> = w.lines[0].vertices.iter().map(|v| v.at).collect();
        assert!(close(v[2], [-3.0, 4.0, 2.0]) && close(v[3], [-3.0, 0.0, 2.0]));
        assert!(w.lines[0].note.contains("4.000 x 3.000"));
        let w = process(&[shot(5, 0.0, 0.0, 1.0, "TK1 RECT")], &table());
        assert_eq!(w.warnings[0].point, 5);
    }

    #[test]
    fn report_lists_layers_and_every_warning_with_its_point() {
        let shots = vec![
            shot(1, 0.0, 0.0, 0.0, "EP1"),
            shot(2, 1.0, 0.0, 0.0, "EP1"),
            shot(3, 0.0, 0.0, 0.0, "TREE"),
            shot(4, 0.0, 0.0, 0.0, "TK9"),
        ];
        let r = report(&process(&shots, &table()));
        assert_eq!(
            r,
            vec![
                "KERB: 0 line(s), 1 point(s)",
                "ROAD-EDGE: 1 line(s), 0 point(s)",
                "VEGETATION: 0 line(s), 1 point(s)",
                "Point 4: TK9: a line code with one shot; kept as a point"
            ]
        );
    }

    /// `shots` moved to survey coordinates (easting 500 000, northing 6 000 000).
    fn far(shots: &[Shot]) -> Vec<Shot> {
        shots
            .iter()
            .map(|s| Shot {
                at: [s.at[0] + 500_000.0, s.at[1] + 6_000_000.0, s.at[2]],
                ..s.clone()
            })
            .collect()
    }

    #[test]
    fn outputs_by_keyword() {
        assert_eq!(Output::parse("figures"), Some(Output::Figures));
        assert_eq!(Output::parse("FEAT"), Some(Output::FeatureLines));
        assert_eq!(Output::parse("p"), Some(Output::Polylines));
        assert_eq!(Output::parse(""), None);
        assert_eq!(Output::parse("blocks"), None);
        for o in [Output::Polylines, Output::Figures, Output::FeatureLines] {
            assert_eq!(Output::parse(o.keyword()), Some(o));
        }
        assert_eq!(Output::default(), Output::Polylines);
    }

    #[test]
    fn feature_line_vertices_keep_the_arc_and_close_the_ring() {
        // The half circle of `three_point_arc_is_a_true_arc`: its two quarter arcs stay
        // arcs, near the origin and at survey coordinates.
        let shots = vec![
            shot(1, -3.0, 0.0, 0.0, "EP1"),
            shot(2, 0.0, 0.0, 0.0, "EP1 BC"),
            shot(3, 5.0, 5.0, 0.5, "EP1"),
            shot(4, 10.0, 0.0, 1.0, "EP1 EC"),
            shot(5, 10.0, -3.0, 1.0, "EP1"),
        ];
        let q = (PI / 8.0).tan();
        for (dx, dy, shots) in [
            (0.0, 0.0, shots.clone()),
            (500_000.0, 6_000_000.0, far(&shots)),
        ] {
            let w = process(&shots, &table());
            assert!(w.warnings.is_empty(), "{:?}", w.warnings);
            let (v, dropped) = path_vertices(&w.lines[0]);
            assert_eq!(dropped, 0);
            let got: Vec<([f64; 3], f64)> = v.iter().map(|v| (v.at, v.bulge)).collect();
            let want = [
                ([-3.0, 0.0, 0.0], 0.0),
                ([0.0, 0.0, 0.0], -q),
                ([5.0, 5.0, 0.5], -q),
                ([10.0, 0.0, 1.0], 0.0),
                ([10.0, -3.0, 1.0], 0.0),
            ];
            assert_eq!(got.len(), want.len());
            for (g, w) in got.iter().zip(want) {
                assert!(close(g.0, [w.0[0] + dx, w.0[1] + dy, w.0[2]]), "{g:?}");
                assert!((g.1 - w.1).abs() < 1e-9, "bulge {} for {}", g.1, w.1);
            }
        }
        // A closed pit: the first point again at the end, without a bulge.
        let pit = process(
            &[
                shot(1, 0.0, 0.0, 9.0, "PIT1"),
                shot(2, 0.0, 2.0, 9.0, "PIT1"),
                shot(3, 1.0, 2.0, 9.0, "PIT1"),
                shot(4, 1.0, 0.0, 9.1, "PIT1"),
            ],
            &table(),
        );
        let (v, _) = path_vertices(&pit.lines[0]);
        assert_eq!(v.len(), 5);
        assert_eq!(v[4].at, v[0].at);
        assert!(v.iter().all(|v| v.bulge == 0.0));
        // A plan circle: two half-circle arcs, then the first point again.
        let circle = process(&[shot(7, 10.0, 10.0, 3.0, "TK1 CIRC 0.5")], &table());
        let (v, _) = path_vertices(&circle.lines[0]);
        let got: Vec<f64> = v.iter().map(|v| v.bulge).collect();
        assert_eq!(got, vec![1.0, 1.0, 0.0]);
        assert!(close(v[0].at, [10.5, 10.0, 3.0]) && close(v[1].at, [9.5, 10.0, 3.0]));
    }

    #[test]
    fn shots_at_one_plan_position_make_one_feature_line_point() {
        // A wall shot top and bottom at one place: the first shot's point stays.
        let w = process(
            &[
                shot(1, 0.0, 0.0, 10.0, "EP1"),
                shot(2, 5.0, 0.0, 10.0, "EP1"),
                shot(3, 5.0, 0.0, 9.0, "EP1"),
                shot(4, 9.0, 0.0, 9.0, "EP1"),
            ],
            &table(),
        );
        let (v, dropped) = path_vertices(&w.lines[0]);
        assert_eq!(dropped, 1);
        let at: Vec<[f64; 3]> = v.iter().map(|v| v.at).collect();
        assert_eq!(
            at,
            vec![[0.0, 0.0, 10.0], [5.0, 0.0, 10.0], [9.0, 0.0, 9.0]]
        );
    }

    #[test]
    fn survey_figures_are_closed_straight_or_three_pis_with_one_arc() {
        let rect = process(
            &[
                shot(1, 0.0, 0.0, 9.0, "PIT1"),
                shot(2, 0.0, 2.0, 9.0, "PIT1"),
                shot(3, 1.0, 2.0, 9.0, "PIT1"),
                shot(4, 1.0, 0.0, 9.0, "PIT1"),
            ],
            &table(),
        );
        assert_eq!(
            figure(&rect.lines[0]),
            Ok(Figure::Straight(vec![
                [0.0, 0.0],
                [0.0, 2.0],
                [1.0, 2.0],
                [1.0, 0.0]
            ]))
        );
        // An open line, a plan circle (two arcs) and a two-shot line make none.
        let open = process(
            &[shot(1, 0.0, 0.0, 0.0, "EP1"), shot(2, 1.0, 0.0, 0.0, "EP1")],
            &table(),
        );
        assert!(figure(&open.lines[0]).unwrap_err().contains("open line"));
        let circle = process(&[shot(7, 0.0, 0.0, 3.0, "TK1 CIRC 0.5")], &table());
        assert!(figure(&circle.lines[0]).unwrap_err().contains("one arc"));
        // A "D": a straight side, then a half circle from the third PI back to the first,
        // turned so the arc leaves the second PI — near the origin and at survey coordinates.
        for (dx, dy) in [(0.0, 0.0), (500_000.0, 6_000_000.0)] {
            let line = Line {
                name: "PIT".into(),
                code: "PIT1".into(),
                layer: "PIT".into(),
                points: vec![1, 2, 3],
                vertices: vec![
                    straight([dx, dy, 9.0]),
                    straight([dx + 4.0, dy, 9.0]),
                    Vertex {
                        at: [dx + 4.0, dy + 2.0, 9.0],
                        bulge: 0.4,
                    },
                ],
                closed: true,
                note: String::new(),
                comments: Vec::new(),
                style: Style::default(),
            };
            assert_eq!(
                figure(&line),
                Ok(Figure::Curved(
                    [[dx + 4.0, dy], [dx + 4.0, dy + 2.0], [dx, dy]],
                    0.4
                ))
            );
        }
    }

    #[test]
    fn repeated_names_are_counted_on() {
        let mut taken: std::collections::HashSet<String> = ["EP".to_string()].into();
        assert_eq!(unique_name("EP", &mut taken), "EP (2)");
        assert_eq!(unique_name("ep", &mut taken), "ep (3)");
        assert_eq!(unique_name("PIT", &mut taken), "PIT");
        assert_eq!(unique_name("PIT", &mut taken), "PIT (2)");
    }

    #[test]
    fn a_table_without_the_drawing_columns_reads_as_before() {
        let t = table();
        assert!(t.codes.iter().all(|c| c.style == Style::default()));
        assert_eq!(t.library, None);
        // A header of five columns ignores whatever follows a row's description.
        let old =
            CodeTable::parse("code,type,layer,rule,description\nFL,line,FENCE,,Fence,DASHED,x\n")
                .unwrap();
        assert_eq!(old.codes[0].style, Style::default());
        let shots = [
            shot(1, 0.0, 0.0, 0.0, "EP1"),
            shot(2, 1.0, 0.0, 0.0, "EP1"),
            shot(3, 5.0, 5.0, 0.0, "TREE"),
        ];
        let w = process(&shots, &t);
        assert_eq!(w.lines[0].style, Style::default());
        assert_eq!(w.points[0].style, Style::default());
    }

    #[test]
    fn drawing_columns_style_lines_and_points() {
        let t = CodeTable::parse(
            "\
code,type,layer,rule,description,linetype,ltscale,colour,symbol,symbol_size
FL,line,FENCE,open,Fence,FENCE-TEXT,0.5,\"255,128,0\",,
WM,line,WATER,,Water main,DASHED,,blue,,
VALVE,point,WATER,,Valve,,,,VALVE,2.5
TREE,point,VEG,,Tree,,,3,TREE,
,library,,,lib/symbols.dxf
",
        )
        .unwrap();
        assert_eq!(t.library.as_deref(), Some("lib/symbols.dxf"));
        let fl = &t.codes[0].style;
        assert_eq!(fl.linetype, "FENCE-TEXT");
        assert_eq!(fl.ltscale, Some(0.5));
        assert_eq!(fl.colour, Some(Colour::Rgb(255, 128, 0)));
        assert_eq!(fl.symbol, "");
        assert_eq!(t.codes[1].style.colour, Some(Colour::Index(5)));
        assert_eq!(
            t.codes[1].style.ltscale, None,
            "empty keeps the entity's own"
        );
        assert_eq!(t.codes[2].style.symbol, "VALVE");
        assert_eq!(t.codes[2].style.symbol_size, 2.5);
        assert_eq!(t.codes[3].style.colour, Some(Colour::Index(3)));
        assert_eq!(
            t.codes[3].style.symbol_size, SYMBOL_SIZE_MM,
            "2 mm when empty"
        );
        let shots = [
            shot(1, 0.0, 0.0, 0.0, "FL1"),
            shot(2, 1.0, 0.0, 0.0, "FL1"),
            shot(3, 5.0, 5.0, 0.0, "VALVE"),
            shot(4, 6.0, 5.0, 0.0, "WM1"),
        ];
        let w = process(&shots, &t);
        assert_eq!(w.lines[0].style, *fl);
        assert_eq!(w.points.len(), 2);
        assert_eq!(w.points[0].style.symbol, "VALVE");
        assert_eq!(
            w.points[1].style.linetype, "DASHED",
            "a line code's lone shot keeps its code's style"
        );
        // Columns in another order, found by the header.
        let t = CodeTable::parse("type,code,symbol,layer\npoint,PIT,PIT-SYM,DRAIN\n");
        assert!(t.is_err(), "a header must start with code,type");
        let t = CodeTable::parse(
            "code,type,symbol size,symbol,layer,Color\nPIT,point,4,PIT-SYM,DRAIN,red\n",
        )
        .unwrap();
        assert_eq!(t.codes[0].layer, "DRAIN");
        assert_eq!(t.codes[0].style.symbol, "PIT-SYM");
        assert_eq!(t.codes[0].style.symbol_size, 4.0);
        assert_eq!(t.codes[0].style.colour, Some(Colour::Index(1)));
        // Without a header the new columns follow the old ones.
        let t = CodeTable::parse("VALVE,point,WATER,,Valve,,,ByBlock,VALVE,3").unwrap();
        assert_eq!(t.codes[0].style.colour, Some(Colour::ByBlock));
        assert_eq!(t.codes[0].style.symbol_size, 3.0);
    }

    #[test]
    fn bad_drawing_values_name_their_line() {
        let head = "code,type,layer,rule,description,linetype,ltscale,colour,symbol,symbol_size\n";
        for (row, what) in [
            ("FL,line,F,,,DASHED,-1,,,", "linetype scale \"-1\""),
            ("FL,line,F,,,DASHED,wide,,,", "linetype scale \"wide\""),
            ("FL,line,F,,,,,purple,,", "unknown colour \"purple\""),
            ("FL,line,F,,,,,0,,", "unknown colour \"0\""),
            ("FL,line,F,,,,,256,,", "unknown colour \"256\""),
            ("FL,line,F,,,,,\"1,2\",,", "unknown colour \"1,2\""),
            ("V,point,W,,,,,,V,0", "symbol size \"0\""),
            (",library,,,", "library row needs a drawing"),
        ] {
            let e = CodeTable::parse(&format!("{head}{row}\n")).unwrap_err();
            assert!(e.starts_with("line 2:") && e.contains(what), "{row}: {e}");
        }
        assert_eq!(Colour::parse(" 7 "), Some(Colour::Index(7)));
        assert_eq!(Colour::parse("White"), Some(Colour::Index(7)));
        assert_eq!(Colour::parse("bylayer"), Some(Colour::ByLayer));
        assert_eq!(Colour::parse("0, 0 ,255"), Some(Colour::Rgb(0, 0, 255)));
        assert_eq!(Colour::parse("0,0,256"), None);
    }

    #[test]
    fn the_shipped_example_table_parses() {
        let t = CodeTable::parse(include_str!(
            "../../../../../assets/linework/linework_codes_example.csv"
        ))
        .unwrap();
        assert!(t.codes.len() >= 10);
        assert!(t.controls.len() == 10);
        assert!(t.codes.iter().any(|c| c.rule == Rule::Closed));
    }
}
