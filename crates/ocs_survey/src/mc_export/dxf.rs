//! A prepared design as a DXF: every line a 3D polyline, each surface's
//! triangles as 3D faces, written as R12 text (no handles or objects
//! section), the release every DXF reader reads.
//!
//! Every line and surface keeps the layer it has in the drawing, name for
//! name. "With string names" adds each line's name the way field
//! controllers read line names from a DXF: extended data on the polyline,
//! a `1001` group naming the registered application (the name tag) and a
//! `1000` string with the line's name. The tag is the user's setting, as
//! the controller expects it.

use super::{fixed, Line, Prepared};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The name tag "with string names" writes the names under; none
    /// writes no names.
    pub name_tag: Option<String>,
    /// Each surface's triangles as 3D faces, on the surface's layer.
    pub faces: bool,
    /// Decimal places of coordinates.
    pub decimals: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { name_tag: None, faces: true, decimals: 4 }
    }
}

/// A layer name as the drawing has it, less only the characters no DXF
/// release takes in a name (`< > / \ " : ; ? * | = '` and control
/// characters, each becoming `_`); spaces are kept. `0` when empty.
pub fn layer(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_control() || "<>/\\\":;?*|='".contains(c) { '_' } else { c }).collect();
    if s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// An application name (the name tag) as R12 symbol tables take it:
/// letters, digits, `$`, `-` and `_` (anything else becomes `_`); `0` when
/// empty.
pub fn symbol(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '$' | '-' | '_') { c } else { '_' }).collect();
    if s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// A group value on one line, at most `limit` bytes.
fn one_line(text: &str, limit: usize) -> String {
    let mut s: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    while s.len() > limit {
        s.pop();
    }
    s
}

struct Out(String);

impl Out {
    fn g(&mut self, code: i32, value: impl std::fmt::Display) {
        let _ = writeln!(self.0, "{code:>3}\n{value}");
    }
    fn xyz(&mut self, k: i32, p: [f64; 3], d: usize) {
        self.g(10 + k, fixed(p[0], d));
        self.g(20 + k, fixed(p[1], d));
        self.g(30 + k, fixed(p[2], d));
    }
}

/// The lines the DXF draws: the design's lines, then each surface's
/// breaklines that are not one of them already.
fn drawn(design: &Prepared) -> Vec<&Line> {
    let mut all: Vec<&Line> = design.lines.iter().collect();
    for checked in &design.surfaces {
        for b in &checked.surface.breaklines {
            if !design.lines.iter().any(|l| l.points == b.points) {
                all.push(b);
            }
        }
    }
    all
}

/// The DXF text of `design`; see the module header.
pub fn write(design: &Prepared, options: &Options) -> String {
    let d = options.decimals;
    let lines = drawn(design);
    let tag = options.name_tag.as_deref().map(symbol).filter(|t| t != "0");
    let mut layers: Vec<String> = vec!["0".into()];
    let mut add = |name: String| {
        if !layers.iter().any(|l| l.eq_ignore_ascii_case(&name)) {
            layers.push(name);
        }
    };
    for line in &lines {
        add(layer(&line.layer));
    }
    if options.faces {
        for s in &design.surfaces {
            add(layer(&s.surface.layer));
        }
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut grow = |p: &[f64; 3]| {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    };
    lines.iter().flat_map(|l| l.points.iter()).for_each(&mut grow);
    if options.faces {
        design.surfaces.iter().flat_map(|s| s.surface.points.iter()).for_each(&mut grow);
    }
    if !min[0].is_finite() {
        (min, max) = ([0.0; 3], [0.0; 3]);
    }

    let mut out = Out(String::new());
    out.g(0, "SECTION");
    out.g(2, "HEADER");
    out.g(9, "$ACADVER");
    out.g(1, "AC1009");
    out.g(9, "$EXTMIN");
    out.xyz(0, min, d);
    out.g(9, "$EXTMAX");
    out.xyz(0, max, d);
    out.g(0, "ENDSEC");

    out.g(0, "SECTION");
    out.g(2, "TABLES");
    out.g(0, "TABLE");
    out.g(2, "LTYPE");
    out.g(70, 1);
    out.g(0, "LTYPE");
    out.g(2, "CONTINUOUS");
    out.g(70, 0);
    out.g(3, "Solid line");
    out.g(72, 65);
    out.g(73, 0);
    out.g(40, "0.0");
    out.g(0, "ENDTAB");
    out.g(0, "TABLE");
    out.g(2, "LAYER");
    out.g(70, layers.len());
    for name in &layers {
        out.g(0, "LAYER");
        out.g(2, name);
        out.g(70, 0);
        out.g(62, 7);
        out.g(6, "CONTINUOUS");
    }
    out.g(0, "ENDTAB");
    out.g(0, "TABLE");
    out.g(2, "APPID");
    let apps: Vec<&str> = std::iter::once("ACAD").chain(tag.as_deref().filter(|t| !t.eq_ignore_ascii_case("ACAD"))).collect();
    out.g(70, apps.len());
    for app in apps {
        out.g(0, "APPID");
        out.g(2, app);
        out.g(70, 0);
    }
    out.g(0, "ENDTAB");
    out.g(0, "ENDSEC");

    out.g(0, "SECTION");
    out.g(2, "ENTITIES");
    for line in &lines {
        let on = layer(&line.layer);
        out.g(0, "POLYLINE");
        out.g(8, &on);
        out.g(66, 1);
        out.xyz(0, [0.0; 3], 1);
        out.g(70, 8 | i32::from(line.closed));
        if let Some(tag) = &tag {
            out.g(1001, tag);
            out.g(1000, one_line(&line.name, 255));
        }
        for p in &line.points {
            out.g(0, "VERTEX");
            out.g(8, &on);
            out.xyz(0, *p, d);
            out.g(70, 32);
        }
        out.g(0, "SEQEND");
        out.g(8, &on);
    }
    if options.faces {
        for checked in &design.surfaces {
            let s = &checked.surface;
            let on = layer(&s.layer);
            for f in &s.faces {
                let [a, b, c] = f.map(|v| s.points[v]);
                out.g(0, "3DFACE");
                out.g(8, &on);
                out.xyz(0, a, d);
                out.xyz(1, b, d);
                out.xyz(2, c, d);
                out.xyz(3, c, d);
            }
        }
    }
    out.g(0, "ENDSEC");
    out.g(0, "EOF");
    out.0
}
