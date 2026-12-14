//! A prepared design as 12da text archives: the lines as named 3D
//! strings, one model per drawing layer, so a line keeps its name and its
//! layer (the model) on the way to the controller; the surfaces in an
//! archive of their own.
//!
//! An archive is plain text: a first line `null -999`, `//` comment lines,
//! then the data. The lines' archive has `model "<name>"` sections, each
//! holding `string super { }` blocks with the string's `name`, `chainage`,
//! `breakline line`, a colour and style, `closed`, its `data_3d { }`
//! points, one `x y z` (easting, northing, level) per line, and
//! `segment_visible_data` (every segment drawn). A surface's breaklines
//! that are not one of the lines go in their own layer's model.
//!
//! The surfaces' archive ([`write_tins`]) uses the block form surface
//! archives use: a `model { name "<layer>" }` block, then a `tin { name
//! "<surface>" points { x y z } triangles { i j k } }` block, the triangles
//! numbering the points from 1.
//!
//! [`write_one`] puts both in one archive: the surfaces' blocks first, then
//! the lines' models, each part in its own layout.

use super::{fixed, Line, Prepared};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Decimal places of coordinates.
    pub decimals: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { decimals: 4 }
    }
}

/// Text made safe inside the archive's double quotes: a `"` becomes `'`,
/// control characters spaces; trimmed.
pub fn quoted(text: &str) -> String {
    let s: String = text.chars().map(|c| if c == '"' { '\'' } else if c.is_control() { ' ' } else { c }).collect();
    format!("\"{}\"", s.trim())
}

/// A model's name: the layer, `0` when it has none.
fn model_name(layer: &str) -> &str {
    if layer.trim().is_empty() {
        "0"
    } else {
        layer.trim()
    }
}

/// The archive's first line and comment header.
fn header(out: &mut String, design: &Prepared) {
    out.push_str("null -999\n");
    out.push_str("// ---------------------------------------------------------------------------\n");
    let _ = writeln!(out, "// written by    : Open CAD Studio");
    let _ = writeln!(out, "// design        : {}", design.name.replace(['\r', '\n'], " "));
    out.push_str("// ---------------------------------------------------------------------------\n");
}

fn string(out: &mut String, line: &Line, d: usize) {
    let _ = writeln!(out, "string super {{");
    let _ = writeln!(out, "  name      {}", quoted(&line.name));
    let _ = writeln!(out, "  chainage  0");
    let _ = writeln!(out, "  breakline line");
    let _ = writeln!(out, "  colour    white");
    let _ = writeln!(out, "  style     \"1\"\n");
    let _ = writeln!(out, "  closed {}", i32::from(line.closed));
    let _ = writeln!(out, "  data_3d {{");
    for p in &line.points {
        let _ = writeln!(out, "    {} {} {}", fixed(p[0], d), fixed(p[1], d), fixed(p[2], d));
    }
    out.push_str("  }\n");
    // Every segment drawn, 16 flags a line.
    out.push_str("  segment_visible_data {\n");
    let flags = vec!["1"; line.points.len()];
    for chunk in flags.chunks(16) {
        let _ = writeln!(out, "    {}", chunk.join(" "));
    }
    out.push_str("  }\n}\n\n");
}

/// The lines' models and strings, after the header.
fn lines_part(out: &mut String, design: &Prepared, d: usize) {
    let mut lines: Vec<&Line> = design.lines.iter().collect();
    for checked in &design.surfaces {
        for b in &checked.surface.breaklines {
            if !design.lines.iter().any(|l| l.points == b.points) {
                lines.push(b);
            }
        }
    }
    // Each model (layer) with its lines, in first-seen order.
    let mut models: Vec<(&str, Vec<&Line>)> = Vec::new();
    for line in lines {
        let model = model_name(&line.layer);
        match models.iter_mut().find(|m| m.0 == model) {
            Some(m) => m.1.push(line),
            None => models.push((model, vec![line])),
        }
    }
    for (model, lines) in &models {
        let _ = writeln!(out, "\nmodel {}\n", quoted(model));
        for line in lines {
            string(out, line, d);
        }
    }
}

/// The surfaces' model and tin blocks, after the header.
fn tins_part(out: &mut String, design: &Prepared, d: usize) {
    for checked in &design.surfaces {
        let s = &checked.surface;
        let _ = writeln!(out, "\nmodel {{\n  name                     {}\n}}", quoted(model_name(&s.layer)));
        let _ = writeln!(out, "tin {{\n  name                     {}\n", quoted(&s.name));
        out.push_str("  points {\n");
        for p in &s.points {
            let _ = writeln!(out, "    {} {} {}", fixed(p[0], d), fixed(p[1], d), fixed(p[2], d));
        }
        out.push_str("  }\n  triangles {\n");
        for f in &s.faces {
            let _ = writeln!(out, "    {} {} {}", f[0] + 1, f[1] + 1, f[2] + 1);
        }
        out.push_str("  }\n}\n");
    }
}

/// Whether `design` has lines for an archive (its own or breaklines).
pub fn has_lines(design: &Prepared) -> bool {
    !design.lines.is_empty() || design.surfaces.iter().any(|s| !s.surface.breaklines.is_empty())
}

/// The 12da text of `design`'s lines; see the module header.
pub fn write(design: &Prepared, options: &Options) -> String {
    let mut out = String::new();
    header(&mut out, design);
    lines_part(&mut out, design, options.decimals);
    out
}

/// The 12da text of `design`'s surfaces and lines in one archive: the
/// surfaces first, then the lines.
pub fn write_one(design: &Prepared, options: &Options) -> String {
    let mut out = String::new();
    header(&mut out, design);
    tins_part(&mut out, design, options.decimals);
    lines_part(&mut out, design, options.decimals);
    out
}

/// The 12da text of `design`'s surfaces; none when it has none. See the
/// module header.
pub fn write_tins(design: &Prepared, options: &Options) -> Option<String> {
    if design.surfaces.is_empty() {
        return None;
    }
    let mut out = String::new();
    header(&mut out, design);
    tins_part(&mut out, design, options.decimals);
    Some(out)
}
