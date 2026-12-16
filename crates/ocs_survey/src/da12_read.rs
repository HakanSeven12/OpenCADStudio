//! Reads a 12da text archive (12d Model): the strings with their model,
//! name and 3D points, the single points, and the TINs with their own
//! triangles. What it cannot read is counted, never guessed.
//!
//! Coordinates are `[east, north, level]` as the file has them.

use crate::mc_export::{chords, Vertex};
use std::collections::BTreeMap;

/// A string of two or more points, arcs already as chords.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub model: String,
    pub name: String,
    pub points: Vec<[f64; 3]>,
    pub closed: bool,
}

/// A string of one point; no level when the file has none for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub model: String,
    pub name: String,
    pub east: f64,
    pub north: f64,
    pub level: Option<f64>,
}

/// A TIN with the triangles the file gives it (indices into `points`).
#[derive(Clone, Debug, PartialEq)]
pub struct Tin {
    pub model: String,
    pub name: String,
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Archive {
    pub lines: Vec<Line>,
    pub points: Vec<Point>,
    pub tins: Vec<Tin>,
    /// What was left out, with how many of each.
    pub skipped: BTreeMap<String, usize>,
    /// What was read but should be looked at.
    pub notes: Vec<String>,
}

/// The text of an archive file: UTF-16 with a byte order mark (as 12d
/// writes them), else UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| read([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[derive(Debug)]
enum Item {
    Word(String),
    Quoted(String),
    Block(Vec<Item>),
}

fn parse_items(text: &str) -> Result<Vec<Item>, String> {
    let mut stack: Vec<Vec<Item>> = vec![Vec::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '{' => {
                if stack.len() > 64 {
                    return Err("the archive's blocks are nested too deeply".into());
                }
                stack.push(Vec::new());
            }
            '}' => {
                let done = stack.pop().unwrap_or_default();
                let Some(parent) = stack.last_mut() else { return Err("the archive has a } with no {".into()) };
                parent.push(Item::Block(done));
            }
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => s.extend(chars.next()),
                        Some(c) => s.push(c),
                        None => return Err("the archive has a quoted name that is not closed".into()),
                    }
                }
                stack.last_mut().expect("root").push(Item::Quoted(s));
            }
            c => {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || matches!(n, '{' | '}' | '"') {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                stack.last_mut().expect("root").push(Item::Word(s));
            }
        }
    }
    if stack.len() != 1 {
        return Err("the archive ends inside a { } block: the file is cut short".into());
    }
    Ok(stack.pop().expect("root"))
}

fn text_of(item: Option<&Item>) -> Option<&str> {
    match item {
        Some(Item::Word(s) | Item::Quoted(s)) => Some(s),
        _ => None,
    }
}

/// The value after keyword `key` at this level of a block.
fn value<'a>(items: &'a [Item], key: &str) -> Option<&'a str> {
    let at = items.iter().position(|i| matches!(i, Item::Word(w) if w.eq_ignore_ascii_case(key)))?;
    text_of(items.get(at + 1))
}

/// The block after keyword `key` at this level of a block.
fn block<'a>(items: &'a [Item], key: &str) -> Option<&'a [Item]> {
    items.windows(2).find_map(|w| match w {
        [Item::Word(k), Item::Block(b)] if k.eq_ignore_ascii_case(key) => Some(b.as_slice()),
        _ => None,
    })
}

fn words(items: &[Item]) -> Vec<&str> {
    items.iter().filter_map(|i| text_of(Some(i))).collect()
}

/// A number of the file, decimal or a hexadecimal float
/// (`0x1.8p+3`, as 12d writes TIN points); none for its null value or
/// the word `null`.
fn number(word: &str, null: f64) -> Option<f64> {
    let v = word.parse::<f64>().ok().or_else(|| hex_float(word))?;
    (v.is_finite() && v != null).then_some(v)
}

fn hex_float(word: &str) -> Option<f64> {
    let (sign, rest) = match word.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, word),
    };
    let rest = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X"))?;
    let (mantissa, exponent) = rest.split_once(['p', 'P'])?;
    let exponent: i32 = exponent.parse().ok()?;
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.len() + fraction.len() == 0 || whole.len() + fraction.len() > 30 {
        return None;
    }
    let mut digits: u128 = 0;
    for c in whole.chars().chain(fraction.chars()) {
        digits = digits * 16 + u128::from(c.to_digit(16)?);
    }
    Some(sign * digits as f64 * 2f64.powi(exponent - 4 * fraction.len() as i32))
}

struct Reader {
    out: Archive,
    null: f64,
    mid_ordinate: f64,
}

impl Reader {
    fn skip(&mut self, what: impl Into<String>) {
        *self.out.skipped.entry(what.into()).or_insert(0) += 1;
    }

    fn walk(&mut self, items: &[Item], model: &mut String) {
        let mut k = 0;
        while k < items.len() {
            let Item::Word(word) = &items[k] else {
                k += 1;
                continue;
            };
            match (word.to_ascii_lowercase().as_str(), items.get(k + 1), items.get(k + 2)) {
                ("null", Some(Item::Word(v)), _) => {
                    if let Ok(v) = v.parse() {
                        self.null = v;
                    }
                    k += 2;
                }
                // `model "x" { strings }`, `model { name "x" }` or `model "x"`.
                ("model", Some(Item::Block(b)), _) => {
                    if let Some(name) = value(b, "name") {
                        *model = name.to_string();
                    }
                    self.walk(b, model);
                    k += 2;
                }
                ("model", Some(Item::Quoted(name) | Item::Word(name)), Some(Item::Block(b))) => {
                    *model = name.clone();
                    self.walk(b, model);
                    k += 3;
                }
                ("model", Some(Item::Quoted(name) | Item::Word(name)), _) => {
                    *model = name.clone();
                    k += 2;
                }
                ("string", Some(Item::Word(kind)), Some(Item::Block(b))) => {
                    self.string(&kind.to_ascii_lowercase(), b, model);
                    k += 3;
                }
                ("tin" | "full_tin", Some(Item::Block(b)), _) => {
                    self.tin(b, model);
                    k += 2;
                }
                ("super_tin", Some(Item::Block(_)), _) => {
                    self.skip(word.to_ascii_lowercase());
                    k += 2;
                }
                _ => k += 1,
            }
        }
    }

    fn string(&mut self, kind: &str, b: &[Item], model: &str) {
        let columns = match kind {
            "2d" => 2,
            "3d" => 3,
            "4d" => 4,
            "polyline" => 5,
            "super" => 0,
            _ => return self.skip(format!("{kind} string")),
        };
        let model = value(b, "model").unwrap_or(model).to_string();
        let name = value(b, "name").unwrap_or("").trim().to_string();
        let common_level = value(b, "z").and_then(|z| number(z, self.null));
        let null = self.null;
        let read = |data: &[Item], columns: usize| -> Option<Vec<(f64, f64, Option<f64>, f64, bool)>> {
            let w = words(data);
            if w.len() % columns != 0 {
                return None;
            }
            w.chunks(columns)
                .map(|row| {
                    let level = if columns == 2 { common_level } else { number(row[2], null) };
                    let (radius, major) = if columns == 5 { (number(row[3], null).unwrap_or(0.0), row[4] == "1") } else { (0.0, false) };
                    Some((number(row[0], null)?, number(row[1], null)?, level, radius, major))
                })
                .collect()
        };
        let rows = if let Some(data) = block(b, "data_3d") {
            read(data, 3)
        } else if let Some(data) = block(b, "data_2d") {
            read(data, 2)
        } else if let (Some(data), true) = (block(b, "data"), columns > 0) {
            read(data, columns)
        } else {
            return self.skip(format!("{kind} string with no points it can read"));
        };
        let Some(mut rows) = rows else { return self.skip(format!("{kind} string with points it cannot read")) };
        // A super string keeps its arcs apart from its points, per segment.
        if let Some(radii) = block(b, "radius_data") {
            let major: Vec<&str> = block(b, "major_data").map(words).unwrap_or_default();
            for (k, r) in words(radii).into_iter().enumerate() {
                if let Some(row) = rows.get_mut(k) {
                    row.3 = number(r, null).unwrap_or(0.0);
                    row.4 = major.get(k) == Some(&"1");
                }
            }
        }
        let closed = matches!(value(b, "closed"), Some("1" | "true" | "TRUE" | "True"));
        match rows.len() {
            0 => self.skip(format!("{kind} string with no points")),
            1 => self.out.points.push(Point { model, name, east: rows[0].0, north: rows[0].1, level: rows[0].2 }),
            _ => {
                if rows.iter().any(|r| r.2.is_none()) {
                    return self.skip("string with a point that has no level");
                }
                let n = rows.len();
                let mut vertices: Vec<Vertex> = (0..n)
                    .map(|k| {
                        let (e, north, level, radius, major) = rows[k];
                        let next = if k + 1 < n { Some(rows[k + 1]) } else if closed { Some(rows[0]) } else { None };
                        let bulge = next.map_or(0.0, |q| bulge([e, north], [q.0, q.1], radius, major));
                        Vertex { point: [e, north, level.unwrap_or_default()], bulge }
                    })
                    .collect();
                // A closed string's last arc runs back to the first point.
                let closing = closed && vertices.last().is_some_and(|v| v.bulge != 0.0);
                if closing {
                    let first = vertices[0];
                    vertices.push(Vertex { bulge: 0.0, ..first });
                }
                let mut points = chords(&vertices, self.mid_ordinate);
                if closing {
                    points.pop();
                }
                self.out.lines.push(Line { model, name, points, closed });
            }
        }
    }

    fn tin(&mut self, b: &[Item], model: &str) {
        let name = value(b, "name").unwrap_or("").trim().to_string();
        let (Some(points), Some(triangles)) = (block(b, "points"), block(b, "triangles")) else {
            return self.skip("tin with no points or triangles");
        };
        let null = self.null;
        let p = words(points);
        let points: Option<Vec<[f64; 3]>> = (p.len() % 3 == 0)
            .then(|| p.chunks(3).map(|c| Some([number(c[0], null)?, number(c[1], null)?, number(c[2], null)?])).collect())
            .flatten();
        let Some(points) = points else { return self.skip("tin with points it cannot read") };
        let t = words(triangles);
        let triangles: Option<Vec<[usize; 3]>> = (t.len() % 3 == 0)
            .then(|| {
                t.chunks(3)
                    .map(|c| {
                        let at = |w: &str| w.parse::<usize>().ok().filter(|v| (1..=points.len()).contains(v)).map(|v| v - 1);
                        Some([at(c[0])?, at(c[1])?, at(c[2])?])
                    })
                    .collect()
            })
            .flatten();
        let Some(mut triangles) = triangles.filter(|t| !t.is_empty()) else { return self.skip("tin with triangles it cannot read") };
        let mut points = points;
        // `nulling`: a flag per triangle, 1 switched off (12d's own edge
        // triangles to its corner points among them), 2 on.
        if let Some(flags) = block(b, "nulling").map(words) {
            if flags.len() != triangles.len() || flags.iter().any(|f| !matches!(*f, "1" | "2")) {
                return self.skip("tin with nulling data it cannot read");
            }
            let mut flags = flags.into_iter();
            triangles.retain(|_| flags.next() == Some("2"));
            if triangles.is_empty() {
                return self.skip("tin with every triangle switched off");
            }
            // Only the points the triangles left use.
            let mut new = vec![usize::MAX; points.len()];
            let mut used = Vec::new();
            for t in &mut triangles {
                for v in t.iter_mut() {
                    if new[*v] == usize::MAX {
                        new[*v] = used.len();
                        used.push(points[*v]);
                    }
                    *v = new[*v];
                }
            }
            points = used;
        }
        // Triangles anticlockwise in plan, as a surface takes them (12d
        // writes them either way round); one with no plan area is left out.
        let before = triangles.len();
        triangles.retain_mut(|t| {
            let [a, b, c] = t.map(|v| points[v]);
            let area2 = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area2 < 0.0 {
                t.swap(1, 2);
            }
            area2 != 0.0
        });
        if triangles.len() < before {
            self.out.notes.push(format!("tin \"{name}\": {} triangle(s) with no plan area left out", before - triangles.len()));
        }
        if triangles.is_empty() {
            return self.skip("tin with no triangle that has plan area");
        }
        self.out.tins.push(Tin { model: model.to_string(), name, points, triangles });
    }
}

/// The bulge of the arc from `a` to `b` of the given radius: a positive
/// radius turns right (clockwise), a negative one left, as 12d has it.
/// 0 for no radius, or a radius too short to span the two points.
pub fn bulge(a: [f64; 2], b: [f64; 2], radius: f64, major: bool) -> f64 {
    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
    let r = radius.abs();
    if r == 0.0 || chord == 0.0 || chord > 2.0 * r * (1.0 + 1e-6) {
        return 0.0;
    }
    let half = (chord / (2.0 * r)).min(1.0).asin();
    let sweep = if major { std::f64::consts::TAU - 2.0 * half } else { 2.0 * half };
    -(sweep / 4.0).tan() * radius.signum()
}

/// Reads an archive. Arcs become chords no farther than `mid_ordinate`
/// (in the file's units) from them.
pub fn read(text: &str, mid_ordinate: f64) -> Result<Archive, String> {
    let items = parse_items(text)?;
    let mut reader = Reader { out: Archive::default(), null: -999.0, mid_ordinate };
    reader.walk(&items, &mut "0".to_string());
    Ok(reader.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: f64 = 500000.0;
    const N: f64 = 6000000.0;

    fn one(text: &str) -> Archive {
        read(text, 0.001).unwrap()
    }

    #[test]
    fn a_super_string_keeps_its_model_name_and_levels() {
        let a = one(r#"null -999
            // a comment
            model "DESIGN FSL"
            string super {
              name "ES10"
              closed 0
              data_3d {
                500000 6000000 10.5
                500010 6000000 10.6
              }
              segment_visible_data { 1 1 }
            }"#);
        assert_eq!(a.lines, [Line { model: "DESIGN FSL".into(), name: "ES10".into(), points: vec![[E, N, 10.5], [E + 10.0, N, 10.6]], closed: false }]);
        assert!(a.skipped.is_empty());
    }

    #[test]
    fn older_string_types_and_models_in_blocks() {
        let a = one(r#"model { name "KERB" }
            string 2d { name "A" z 7 data { 0 0 1 1 } }
            string 3d { model "EDGE" name B data { 0 0 1 1 1 2 } }
            string 4d { name C data { 0 0 1 "a b" 1 1 2 "c" } }"#);
        let got: Vec<(&str, &str, f64)> = a.lines.iter().map(|l| (l.model.as_str(), l.name.as_str(), l.points[1][2])).collect();
        assert_eq!(got, [("KERB", "A", 7.0), ("EDGE", "B", 2.0), ("KERB", "C", 2.0)]);
    }

    #[test]
    fn a_positive_radius_turns_right_and_chords_stay_within_the_mid_ordinate() {
        // North to east round a centre at (10, 0): a right turn.
        let a = one("string polyline { name R data { 0 0 5 10 0  10 10 6 0 0 } }");
        let p = &a.lines[0].points;
        assert!(p.len() > 50);
        for q in p {
            assert!(((q[0] - 10.0).hypot(q[1]) - 10.0).abs() < 1e-9, "{q:?}");
        }
        for w in p.windows(2) {
            let c = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            assert!(10.0 - (100.0 - c * c / 4.0).sqrt() <= 0.001 + 1e-9);
        }
        assert_eq!(*p.last().unwrap(), [10.0, 10.0, 6.0]);
        let left = one("string polyline { name L data { 0 0 5 -10 0  10 10 6 0 0 } }");
        for q in &left.lines[0].points {
            assert!(((q[0]).hypot(q[1] - 10.0) - 10.0).abs() < 1e-9, "{q:?}");
        }
    }

    #[test]
    fn a_super_strings_radii_are_read_per_segment() {
        let a = one("string super { name R data_3d { 0 0 5  10 10 6  20 10 6 } radius_data { 10 0 } major_data { 0 0 } }");
        let p = &a.lines[0].points;
        assert!(p.len() > 50);
        assert_eq!(p[p.len() - 2..], [[10.0, 10.0, 6.0], [20.0, 10.0, 6.0]]);
    }

    #[test]
    fn one_point_strings_are_points_also_without_a_level() {
        let a = one("null -999\nstring super { name PIT data_3d { 1 2 3 } }\nstring super { name NOZ data_3d { 1 2 -999 } }");
        assert_eq!(a.points[0].level, Some(3.0));
        assert_eq!(a.points[1].level, None);
    }

    #[test]
    fn a_tin_keeps_the_triangles_it_has() {
        let a = one(r#"model { name "DESIGN" }
            tin { name "FSL"
              points { 0 0 1  10 0 2  10 10 3  0 10 4 }
              triangles { 1 2 4  2 3 4 } }"#);
        assert_eq!(a.tins[0].triangles, [[0, 1, 3], [1, 2, 3]]);
        assert_eq!((a.tins[0].model.as_str(), a.tins[0].name.as_str()), ("DESIGN", "FSL"));
    }

    #[test]
    fn a_full_tin_has_hex_points_and_switched_off_triangles() {
        let a = one("model \"D\" full_tin { name \"F\"
            points { 0x0p+0 0x0.0p+0 0x0p+0  0x1.4p+3 0x0p+0 0x1p+1  0x1.4p+3 0x1.4p+3 0x1.8p+1  0x0p+0 0x1.4p+3 0x1p+2 }
            triangles { 1 2 4  2 3 4 }
            nulling { 1 2 } }");
        assert_eq!(a.tins[0].points, [[10.0, 0.0, 2.0], [10.0, 10.0, 3.0], [0.0, 10.0, 4.0]]);
        assert_eq!(a.tins[0].triangles, [[0, 1, 2]]);
    }

    #[test]
    fn clockwise_triangles_are_turned_and_flat_ones_left_out() {
        let a = one("tin { name T points { 0 0 1  10 0 2  0 10 3  20 0 4 } triangles { 1 3 2  1 2 4 } }");
        assert_eq!(a.tins[0].triangles, [[0, 1, 2]]);
        assert_eq!(a.notes.len(), 1);
    }

    #[test]
    fn what_cannot_be_read_is_counted() {
        let a = one(r#"string text { data { 0 0 0 } }
            string drainage { name D data { 0 0 0 } }
            string super { name X data_3d { 0 0 1  1 1 -999 } }
            tin { name T points { 0 0 1 } triangles { 1 2 3 } }"#);
        assert!(a.lines.is_empty() && a.points.is_empty() && a.tins.is_empty());
        let counted: Vec<&str> = a.skipped.keys().map(String::as_str).collect();
        assert_eq!(counted, ["drainage string", "string with a point that has no level", "text string", "tin with triangles it cannot read"]);
    }

    #[test]
    fn a_cut_short_file_is_refused() {
        assert!(read("string super { data_3d { 0 0 1", 0.001).is_err());
    }

    #[test]
    fn utf16_with_a_byte_order_mark() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "null -999".encode_utf16() {
            bytes.extend(u.to_le_bytes());
        }
        assert_eq!(decode(&bytes), "null -999");
    }
}
