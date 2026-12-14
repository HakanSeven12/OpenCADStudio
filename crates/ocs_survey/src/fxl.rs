//! Trimble feature libraries (`.fxl`, as Trimble Business Center and the
//! Feature Definition Manager export them) read into the parts a code
//! table needs (#4698): point, line and polygon codes, control codes, the
//! symbols of the point codes and the line styles of the line codes.
//!
//! Pure logic. [`read`] returns a [`FeatureLibrary`]; [`code_table_csv`]
//! writes it as the PROCESSLINEWORK code table. Line styles come out as
//! complex linetype elements ([`LineStyle::elements`]): one text or shape
//! per dash or gap, so a gap holding several marks is split at each one.
//!
//! What the reader does not use (label styles, layer groups, feature
//! attributes, code groups) is passed over; an element it does not know
//! inside a symbol or a line style is skipped with a warning, never a
//! failure.
//!
//! Units: symbols are drawn in unit coordinates (a circle of radius 0.5 is
//! the full symbol size); line style patterns are paper millimetres.

use std::collections::{BTreeMap, HashSet};

/// A colour of the library. Trimble writes `AARRGGBB`; an alpha below `FF`
/// (`FE000000`) is "by layer".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    ByLayer,
    Rgb(u8, u8, u8),
}

impl Colour {
    fn parse(text: &str) -> Option<Colour> {
        let t = text.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("empty") {
            return None;
        }
        let v = u32::from_str_radix(t, 16).ok().filter(|_| t.len() == 8)?;
        let [a, r, g, b] = v.to_be_bytes();
        Some(if a == 0xFF {
            Colour::Rgb(r, g, b)
        } else {
            Colour::ByLayer
        })
    }

    /// The colour as a code-table field: empty for by layer, a colour name
    /// for the seven standard colours, else `"r,g,b"` in quotes.
    pub fn field(self) -> String {
        match self {
            Colour::ByLayer => String::new(),
            Colour::Rgb(r, g, b) => {
                let names = [
                    ((255, 0, 0), "red"),
                    ((255, 255, 0), "yellow"),
                    ((0, 255, 0), "green"),
                    ((0, 255, 255), "cyan"),
                    ((0, 0, 255), "blue"),
                    ((255, 0, 255), "magenta"),
                    ((255, 255, 255), "white"),
                ];
                match names.iter().find(|(c, _)| *c == (r, g, b)) {
                    Some((_, name)) => name.to_string(),
                    None => format!("\"{r},{g},{b}\""),
                }
            }
        }
    }
}

/// A point code.
#[derive(Debug, Clone, PartialEq)]
pub struct PointCode {
    pub code: String,
    pub description: String,
    pub layer: String,
    pub colour: Option<Colour>,
    /// Name of its symbol (upper case); empty when it has none.
    pub symbol: String,
    /// Symbol size on paper, millimetres.
    pub symbol_size: f64,
}

/// A line or polygon code.
#[derive(Debug, Clone, PartialEq)]
pub struct LineCode {
    pub code: String,
    pub description: String,
    pub layer: String,
    pub colour: Option<Colour>,
    /// Line style name; empty for a solid line.
    pub line_style: String,
    pub line_style_scale: f64,
    /// A polygon code: its lines close.
    pub closed: bool,
}

/// A control code and the PROCESSLINEWORK action it stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlCode {
    pub code: String,
    pub action: &'static str,
    pub description: String,
}

/// One drawn piece of a symbol, in unit coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum SymbolItem {
    /// A polyline through its points.
    Line(Vec<[f64; 2]>),
    /// An arc counter-clockwise from `start_deg` through `sweep_deg`
    /// (negative clockwise); a sweep of 360° is a circle.
    Arc {
        centre: [f64; 2],
        radius: f64,
        start_deg: f64,
        sweep_deg: f64,
    },
    /// Text whose baseline starts at `at`.
    Text {
        text: String,
        at: [f64; 2],
        height: f64,
        angle_deg: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    /// Upper case, as the point codes name it.
    pub name: String,
    pub items: Vec<SymbolItem>,
}

/// A text or shape drawn by a linetype element, at the element's end
/// moved by `x` along the line and `y` across it (paper mm).
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Text {
        text: String,
        height: f64,
        x: f64,
        y: f64,
        angle_deg: f64,
    },
    /// Shape `number` of shape file `file` (named `name` in the library).
    Shape {
        name: String,
        file: String,
        number: u16,
        scale: f64,
        x: f64,
        y: f64,
        angle_deg: f64,
    },
}

/// One element of a linetype: a dash (`length` > 0), a gap (< 0) or a dot
/// (0), and the one mark drawn at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub length: f64,
    pub mark: Option<Mark>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineStyle {
    pub name: String,
    pub description: String,
    /// Pattern length, paper mm.
    pub length: f64,
    pub elements: Vec<Element>,
}

impl LineStyle {
    /// The shape files its marks need.
    pub fn shape_files(&self) -> impl Iterator<Item = &str> {
        self.elements.iter().filter_map(|e| match &e.mark {
            Some(Mark::Shape { file, .. }) => Some(file.as_str()),
            _ => None,
        })
    }
}

/// What a feature library holds for a code table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeatureLibrary {
    pub points: Vec<PointCode>,
    pub lines: Vec<LineCode>,
    pub controls: Vec<ControlCode>,
    pub symbols: Vec<Symbol>,
    pub line_styles: Vec<LineStyle>,
    /// What was skipped or guessed, one line each.
    pub warnings: Vec<String>,
}

impl FeatureLibrary {
    /// The shape files the line styles need, lower case, each once.
    pub fn shape_files(&self) -> Vec<String> {
        let mut files: Vec<String> = self
            .line_styles
            .iter()
            .flat_map(|s| s.shape_files())
            .map(str::to_ascii_lowercase)
            .collect();
        files.sort();
        files.dedup();
        files
    }
}

/// The element's local name (namespaces dropped).
fn tag(n: roxmltree::Node) -> &'static str {
    // Only the names compared below matter; anything else is "other".
    const NAMES: [&str; 30] = [
        "FeatureCodingDefinitions",
        "LineStyleDefinitions",
        "LineStyleDefinition",
        "SymbolDefinitions",
        "SymbolDefinition",
        "FeatureDefinitions",
        "PointFeatureDefinition",
        "LineFeatureDefinition",
        "PolygonFeatureDefinition",
        "ControlCodeDefinitions",
        "ControlCodeDefinition",
        "Component",
        "Pattern",
        "Line",
        "Arc",
        "Text",
        "Symbol",
        "Symbols",
        "Location",
        "Offset",
        "Height",
        "Radius",
        "StartAngle",
        "DeltaAngle",
        "Orientation",
        "Units",
        "Attributes",
        "PatternType",
        "Polygon",
        "Circle",
    ];
    let name = n.tag_name().name();
    NAMES
        .iter()
        .find(|t| **t == name)
        .copied()
        .unwrap_or("other")
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn child_text<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| c.text()).map(str::trim)
}

fn number(text: Option<&str>) -> Option<f64> {
    text.and_then(|t| t.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn xy(n: Option<roxmltree::Node>) -> Option<[f64; 2]> {
    let n = n?;
    Some([number(n.attribute("X"))?, number(n.attribute("Y"))?])
}

fn angle(n: roxmltree::Node) -> f64 {
    child(n, "Orientation")
        .and_then(|o| number(o.attribute("Angle")))
        .unwrap_or(0.0)
}

/// Warnings counted by what they say, written once each with the count.
#[derive(Default)]
struct Notes(BTreeMap<String, usize>);

impl Notes {
    fn add(&mut self, note: String) {
        *self.0.entry(note).or_default() += 1;
    }

    fn lines(self) -> Vec<String> {
        self.0
            .into_iter()
            .map(|(note, n)| {
                if n > 1 {
                    format!("{note} ({n}×)")
                } else {
                    note
                }
            })
            .collect()
    }
}

/// The feature library in `text`. An error only when it is not a feature
/// library at all; anything inside it that cannot be used is a warning.
pub fn read(text: &str) -> Result<FeatureLibrary, String> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("not an XML file ({e})"))?;
    let root = doc.root_element();
    if tag(root) != "FeatureCodingDefinitions" {
        return Err(format!(
            "not a feature library (its root is <{}>)",
            root.tag_name().name()
        ));
    }
    let mut lib = FeatureLibrary::default();
    let mut notes = Notes::default();
    for n in root.descendants().filter(|n| n.is_element()) {
        match tag(n) {
            "SymbolDefinition" => {
                if let Some(s) = symbol(n, &mut notes) {
                    lib.symbols.push(s);
                }
            }
            "LineStyleDefinition" => {
                if let Some(s) = line_style(n, &mut notes) {
                    lib.line_styles.push(s);
                }
            }
            _ => {}
        }
    }
    let mut codes: HashSet<String> = HashSet::new();
    let mut take = |code: Option<&str>, what: &str, notes: &mut Notes| -> Option<String> {
        let code = code.unwrap_or("").trim();
        if code.is_empty() {
            notes.add(format!("a {what} code without a code is left out"));
            return None;
        }
        if code.contains(char::is_whitespace) || code.contains(',') {
            notes.add(format!(
                "code \"{code}\" has a space or comma; a code table code is one word, left out"
            ));
            return None;
        }
        if !codes.insert(code.to_ascii_uppercase()) {
            notes.add(format!(
                "code {code} is defined twice; the first definition is kept"
            ));
            return None;
        }
        Some(code.to_string())
    };
    for n in root.descendants().filter(|n| n.is_element()) {
        let layer = || {
            let l = n.attribute("Layer").unwrap_or("").trim();
            if l.is_empty() { "0" } else { l }.to_string()
        };
        let description = || n.attribute("Name").unwrap_or("").trim().to_string();
        match tag(n) {
            "PointFeatureDefinition" => {
                let Some(code) = take(n.attribute("Code"), "point", &mut notes) else {
                    continue;
                };
                let mut colour = n.attribute("Color").and_then(Colour::parse);
                let (mut symbol, mut size) = (String::new(), 0.0);
                if let Some(s) = child(n, "Symbols").and_then(|s| child(s, "Symbol")) {
                    let name = child_text(s, "SymbolName")
                        .filter(|t| !t.is_empty())
                        .or_else(|| child_text(s, "Name"))
                        .unwrap_or("");
                    symbol = name.to_ascii_uppercase();
                    let value = |what: &str| {
                        number(child(s, what).and_then(|v| child_text(v, "FixedValue")))
                    };
                    size =
                        value("DimensionOneValue").unwrap_or(1.0) * value("Scale").unwrap_or(1.0);
                    if let Some(c) = child_text(s, "Color").and_then(Colour::parse) {
                        colour = Some(c);
                    }
                    if child_text(s, "Dimensioning")
                        .is_some_and(|d| d.eq_ignore_ascii_case("ground"))
                    {
                        notes.add(format!(
                            "point code {code}: its symbol size is in ground units; written as paper millimetres"
                        ));
                    }
                    if !symbol.is_empty() && !lib.symbols.iter().any(|d| d.name == symbol) {
                        notes.add(format!(
                            "point code {code}: symbol {symbol} is not defined in the library"
                        ));
                    }
                }
                if size.is_nan() || size <= 0.0 {
                    size = 2.0;
                }
                lib.points.push(PointCode {
                    code,
                    description: description(),
                    layer: layer(),
                    colour,
                    symbol,
                    symbol_size: size,
                });
            }
            "LineFeatureDefinition" | "PolygonFeatureDefinition" => {
                let closed = tag(n) == "PolygonFeatureDefinition";
                let what = if closed { "polygon" } else { "line" };
                let Some(code) = take(n.attribute("Code"), what, &mut notes) else {
                    continue;
                };
                let style = n.attribute("LineStyleName").unwrap_or("").trim();
                let plain = style.replace(' ', "").to_ascii_lowercase();
                let style = if ["solid", "bylayer", "continuous"].contains(&plain.as_str()) {
                    ""
                } else {
                    style
                };
                if !style.is_empty()
                    && !lib
                        .line_styles
                        .iter()
                        .any(|s| s.name.eq_ignore_ascii_case(style))
                {
                    notes.add(format!(
                        "{what} code {code}: line style {style} is not defined in the library"
                    ));
                }
                let scale = number(n.attribute("LineStyleScale"))
                    .filter(|s| *s > 0.0)
                    .unwrap_or(1.0);
                lib.lines.push(LineCode {
                    code,
                    description: description(),
                    layer: layer(),
                    colour: n.attribute("Color").and_then(Colour::parse),
                    line_style: style.to_string(),
                    line_style_scale: scale,
                    closed,
                });
            }
            _ => {}
        }
    }
    for n in root
        .descendants()
        .filter(|n| n.is_element() && tag(*n) == "ControlCodeDefinition")
    {
        let kind = n.attribute("Type").unwrap_or("");
        let action = match kind {
            "Start" => "start",
            "End" => "end",
            "Close" => "close",
            "NewArc" => "arc-start",
            "EndOnArc" => "arc-end",
            "StartArc" => "tangent-arc-start",
            "EndArc" => "tangent-arc-end",
            "StartCircleEdge" => "circle-edge",
            "StartCircleCenter" => "circle-centre",
            "StartRectangle" => "rectangle",
            other => {
                notes.add(format!(
                    "control code type {other} is not a PROCESSLINEWORK control; left out"
                ));
                continue;
            }
        };
        let Some(code) = take(n.attribute("Code"), "control", &mut notes) else {
            continue;
        };
        lib.controls.push(ControlCode {
            code,
            action,
            description: n.attribute("Description").unwrap_or("").trim().to_string(),
        });
    }
    lib.warnings = notes.lines();
    Ok(lib)
}

/// A symbol definition; `None` (with a warning) when it has no name.
fn symbol(n: roxmltree::Node, notes: &mut Notes) -> Option<Symbol> {
    let name = n
        .attribute("Name")
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if name.is_empty() {
        notes.add("a symbol without a name is left out".to_string());
        return None;
    }
    let mut items = Vec::new();
    for comp in n
        .children()
        .filter(|c| c.is_element() && tag(*c) == "Component")
    {
        for e in comp.children().filter(|c| c.is_element()) {
            let item = match tag(e) {
                "Line" => {
                    let points: Vec<[f64; 2]> = e
                        .children()
                        .filter(|c| c.is_element() && tag(*c) == "Location")
                        .filter_map(|c| xy(Some(c)))
                        .collect();
                    (points.len() >= 2).then_some(SymbolItem::Line(points))
                }
                "Arc" => symbol_arc(e),
                "Text" => symbol_text(e),
                _ => {
                    notes.add(format!(
                        "symbol element <{}> is not supported; skipped",
                        e.tag_name().name()
                    ));
                    continue;
                }
            };
            match item {
                Some(item) => items.push(item),
                None => notes.add(format!(
                    "symbol {name}: an incomplete <{}> is skipped",
                    e.tag_name().name()
                )),
            }
        }
    }
    Some(Symbol { name, items })
}

fn symbol_arc(e: roxmltree::Node) -> Option<SymbolItem> {
    let radius = number(child_text(e, "Radius")).filter(|r| *r > 0.0)?;
    Some(SymbolItem::Arc {
        centre: xy(child(e, "Location"))?,
        radius,
        start_deg: number(child_text(e, "StartAngle")).unwrap_or(0.0),
        sweep_deg: number(child_text(e, "DeltaAngle")).unwrap_or(360.0),
    })
}

fn symbol_text(e: roxmltree::Node) -> Option<SymbolItem> {
    Some(SymbolItem::Text {
        text: child_text(e, "Text").unwrap_or("").to_string(),
        at: xy(child(e, "Location"))?,
        height: number(child_text(e, "Height")).filter(|h| *h > 0.0)?,
        angle_deg: angle(e),
    })
}

/// A line style as linetype elements; `None` (with a warning) when it has
/// no name or no pattern.
fn line_style(n: roxmltree::Node, notes: &mut Notes) -> Option<LineStyle> {
    let name = n.attribute("Name").unwrap_or("").trim().to_string();
    if name.is_empty() {
        notes.add("a line style without a name is left out".to_string());
        return None;
    }
    let mut factor = 1.0;
    if let Some(units) = child(n, "Units") {
        if units
            .attribute("Length")
            .is_some_and(|l| l.eq_ignore_ascii_case("imperial"))
        {
            factor = 25.4;
        }
        if units
            .attribute("Reference")
            .is_some_and(|r| !r.eq_ignore_ascii_case("paper"))
        {
            notes.add(format!(
                "line style {name}: its pattern is in ground units; written as paper millimetres"
            ));
        }
    }
    let patterns: Vec<roxmltree::Node> = n
        .children()
        .filter(|c| c.is_element() && tag(*c) == "Pattern")
        .collect();
    let Some(pattern) = patterns.first() else {
        notes.add(format!("line style {name} has no pattern; left out"));
        return None;
    };
    if patterns.len() > 1 {
        notes.add(format!("line style {name}: only its first pattern is used"));
    }
    let mut dashes = Vec::new();
    let mut marks = Vec::new();
    for e in pattern.children().filter(|c| c.is_element()) {
        match tag(e) {
            "Line" => {
                let points: Vec<[f64; 2]> = e
                    .children()
                    .filter(|c| c.is_element() && tag(*c) == "Location")
                    .filter_map(|c| xy(Some(c)))
                    .collect();
                let (Some(a), Some(b)) = (points.first(), points.last()) else {
                    continue;
                };
                if points.iter().any(|p| p[1].abs() > 1e-9) {
                    notes.add(format!(
                        "line style {name}: a dash off the line is drawn on it"
                    ));
                }
                let (from, to) = (a[0].min(b[0]) * factor, a[0].max(b[0]) * factor);
                dashes.push((from, to));
            }
            "Text" | "Symbol" => {
                let at = xy(child(e, "Location")).unwrap_or([0.0, 0.0]);
                let off = xy(child(e, "Offset")).unwrap_or([0.0, 0.0]);
                let x = (at[0] + off[0]) * factor;
                let mark = if tag(e) == "Text" {
                    let height = number(child_text(e, "Height")).unwrap_or(2.5) * factor;
                    Mark::Text {
                        text: child(e, "Text")
                            .and_then(|t| t.text())
                            .unwrap_or("")
                            .to_string(),
                        height,
                        x: 0.0,
                        // The text sits centred on the location's height.
                        y: (at[1] + off[1]) * factor - height / 2.0,
                        angle_deg: angle(e),
                    }
                } else {
                    let full = e.attribute("Name").unwrap_or("");
                    let Some((shape, file, number)) = shape_reference(full) else {
                        notes.add(format!(
                            "line style {name}: symbol {full} is not a shape-file shape (NAME[file.shx:number]); skipped"
                        ));
                        continue;
                    };
                    Mark::Shape {
                        name: shape,
                        file,
                        number,
                        scale: self::number(e.attribute("Scale")).unwrap_or(1.0) * factor,
                        x: 0.0,
                        y: (at[1] + off[1]) * factor,
                        angle_deg: angle(e),
                    }
                };
                marks.push((x, mark));
            }
            _ => notes.add(format!(
                "line style element <{}> is not supported; skipped",
                e.tag_name().name()
            )),
        }
    }
    let total = number(pattern.attribute("TotalLength")).unwrap_or(0.0) * factor;
    let total = dashes.iter().map(|d| d.1).fold(total, f64::max);
    if total.is_nan() || total <= 0.0 {
        notes.add(format!("line style {name} has an empty pattern; left out"));
        return None;
    }
    let elements = pattern_elements(total, &dashes, marks);
    Some(LineStyle {
        description: n.attribute("Description").unwrap_or("").trim().to_string(),
        name,
        length: total,
        elements,
    })
}

/// `NAME[file.shx:number]` as (name, file, number).
fn shape_reference(full: &str) -> Option<(String, String, u16)> {
    let (name, rest) = full.split_once('[')?;
    let (file, number) = rest.strip_suffix(']')?.rsplit_once(':')?;
    let number: u16 = number.trim().parse().ok().filter(|n| *n > 0)?;
    let file = file.trim();
    (!file.is_empty()).then(|| (name.trim().to_string(), file.to_string(), number))
}

/// The linetype elements of a pattern `total` long with dashes from–to
/// (on the line, in any order) and marks at positions along it. A linetype
/// draws one text or shape per element, at the element's end: every dash
/// or gap is cut where a mark sits, so each mark gets an element ending at
/// it. A second mark at the same place goes on the next free element,
/// shifted back to its place. The elements add up to `total`.
pub fn pattern_elements(
    total: f64,
    dashes: &[(f64, f64)],
    marks: Vec<(f64, Mark)>,
) -> Vec<Element> {
    const EPS: f64 = 1e-9;
    // Dashes and gaps along [0, total]: (length, end).
    let mut spans: Vec<(f64, f64)> = Vec::new();
    let mut sorted: Vec<(f64, f64)> = dashes
        .iter()
        .map(|&(a, b)| (a.clamp(0.0, total), b.clamp(0.0, total)))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pos = 0.0;
    for (a, b) in sorted {
        if b - a < EPS {
            // A dot, where no dash already is.
            if a + EPS >= pos {
                if a > pos + EPS {
                    spans.push((-(a - pos), a));
                }
                spans.push((0.0, a));
                pos = a;
            }
            continue;
        }
        if b <= pos + EPS {
            continue;
        }
        let a = a.max(pos);
        if a > pos + EPS {
            spans.push((-(a - pos), a));
        }
        match spans.last_mut() {
            // Overlapping or touching dashes are one dash.
            Some(last) if last.0 > 0.0 && (last.1 - a).abs() < EPS => {
                last.0 += b - a;
                last.1 = b;
            }
            _ => spans.push((b - a, b)),
        }
        pos = b;
    }
    if total > pos + EPS {
        spans.push((-(total - pos), total));
    }
    // Positions of the marks inside the period: 0 is the period's end.
    let marks: Vec<(f64, Mark)> = marks
        .into_iter()
        .map(|(x, m)| {
            let x = x.rem_euclid(total);
            (if x < EPS || total - x < EPS { total } else { x }, m)
        })
        .collect();
    let mut cuts: Vec<f64> = marks.iter().map(|m| m.0).collect();
    cuts.sort_by(f64::total_cmp);
    let mut ends: Vec<f64> = Vec::new();
    let mut elements: Vec<Element> = Vec::new();
    let mut start = 0.0;
    for (length, end) in spans {
        let sign = if length < 0.0 { -1.0 } else { 1.0 };
        if length != 0.0 {
            for &c in &cuts {
                if c > start + EPS && c < end - EPS {
                    elements.push(Element {
                        length: sign * (c - start),
                        mark: None,
                    });
                    ends.push(c);
                    start = c;
                }
            }
        }
        elements.push(Element {
            length: if length == 0.0 {
                0.0
            } else {
                sign * (end - start)
            },
            mark: None,
        });
        ends.push(end);
        start = end;
    }
    let n = elements.len();
    for (x, mark) in marks {
        let at = ends
            .iter()
            .position(|e| (e - x).abs() < 1e-6)
            .unwrap_or(n - 1);
        // That element, else the next free ones (wrapping into the next
        // period), else the ones before it.
        let order = (0..n).map(|k| (at + k) % n);
        let Some(k) = order.into_iter().find(|k| elements[*k].mark.is_none()) else {
            continue;
        };
        let end = if k >= at { ends[k] } else { ends[k] + total };
        let dx = x - end;
        elements[k].mark = Some(match mark {
            Mark::Text {
                text,
                height,
                x,
                y,
                angle_deg,
            } => Mark::Text {
                text,
                height,
                x: x + dx,
                y,
                angle_deg,
            },
            Mark::Shape {
                name,
                file,
                number,
                scale,
                x,
                y,
                angle_deg,
            } => Mark::Shape {
                name,
                file,
                number,
                scale,
                x: x + dx,
                y,
                angle_deg,
            },
        });
    }
    elements
}

/// One CSV field, quoted when it holds a comma or a quote or starts a
/// comment.
fn csv(field: &str) -> String {
    if field.contains([',', '"']) || field.starts_with('#') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn decimal(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The library as a PROCESSLINEWORK code table: a header, a row per point,
/// line and control code, and a `library` row naming `library_file` (the
/// drawing with the symbols and linetypes) when it is not empty.
pub fn code_table_csv(lib: &FeatureLibrary, library_file: &str) -> String {
    let mut out = String::from(
        "code,type,layer,rule,description,linetype,ltscale,colour,symbol,symbol_size\n",
    );
    let colour = |c: Option<Colour>| c.map(Colour::field).unwrap_or_default();
    for p in &lib.points {
        let size = if p.symbol.is_empty() {
            String::new()
        } else {
            decimal(p.symbol_size)
        };
        out += &format!(
            "{},point,{},,{},,,{},{},{}\n",
            csv(&p.code),
            csv(&p.layer),
            csv(&p.description),
            colour(p.colour),
            csv(&p.symbol),
            size
        );
    }
    for l in &lib.lines {
        let scale = if l.line_style.is_empty() || l.line_style_scale == 1.0 {
            String::new()
        } else {
            decimal(l.line_style_scale)
        };
        out += &format!(
            "{},line,{},{},{},{},{},{},,\n",
            csv(&l.code),
            csv(&l.layer),
            if l.closed { "closed" } else { "open" },
            csv(&l.description),
            csv(&l.line_style),
            scale,
            colour(l.colour)
        );
    }
    for c in &lib.controls {
        out += &format!(
            "{},control,,{},{}\n",
            csv(&c.code),
            c.action,
            csv(&c.description)
        );
    }
    if !library_file.is_empty() {
        out += &format!(",library,,,{}\n", csv(library_file));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(x: f64) -> (f64, Mark) {
        (
            x,
            Mark::Text {
                text: "T".into(),
                height: 2.5,
                x: 0.0,
                y: -1.25,
                angle_deg: 0.0,
            },
        )
    }

    fn total(e: &[Element]) -> f64 {
        e.iter().map(|e| e.length.abs()).sum()
    }

    #[test]
    fn a_gap_with_two_marks_is_split_at_each() {
        let e = pattern_elements(10.0, &[(0.0, 4.0)], vec![text(5.0), text(8.0)]);
        let lengths: Vec<f64> = e.iter().map(|e| e.length).collect();
        assert_eq!(lengths, vec![4.0, -1.0, -3.0, -2.0]);
        assert!(e[1].mark.is_some() && e[2].mark.is_some());
        assert!((total(&e) - 10.0).abs() < 1e-12);
    }

    #[test]
    fn two_marks_at_one_place_take_two_elements_and_keep_their_place() {
        let e = pattern_elements(10.0, &[(0.0, 5.0)], vec![text(5.0), text(5.0)]);
        assert_eq!(e.len(), 2);
        assert!(e.iter().all(|e| e.mark.is_some()), "one mark each");
        let Some(Mark::Text { x, .. }) = &e[1].mark else {
            unreachable!()
        };
        assert!((x + 5.0).abs() < 1e-12, "shifted back to 5: {x}");
    }

    #[test]
    fn a_mark_at_the_start_rides_on_the_period_end() {
        let e = pattern_elements(8.0, &[(0.0, 2.5), (2.5, 5.0)], vec![text(0.0)]);
        // The touching dashes are one.
        assert_eq!(
            e.iter().map(|e| e.length).collect::<Vec<_>>(),
            vec![5.0, -3.0]
        );
        assert!(e[1].mark.is_some());
    }

    #[test]
    fn colours() {
        assert_eq!(Colour::parse("FE000000"), Some(Colour::ByLayer));
        assert_eq!(
            Colour::parse("FFFF0000").map(Colour::field).as_deref(),
            Some("red")
        );
        assert_eq!(
            Colour::parse("FFA52A2A").map(Colour::field).as_deref(),
            Some("\"165,42,42\"")
        );
        assert_eq!(Colour::parse("Empty"), None);
    }

    #[test]
    fn shape_references() {
        assert_eq!(
            shape_reference("TICK[ticks.shx:3]"),
            Some(("TICK".into(), "ticks.shx".into(), 3))
        );
        assert_eq!(shape_reference("TICK"), None);
    }
}
