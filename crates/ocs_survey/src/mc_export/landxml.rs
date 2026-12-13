//! A prepared design as a LandXML 1.2 file: each surface with its
//! boundaries, named breaklines, points and triangles, and the lines as
//! named plan features.
//!
//! Written to the LandXML 1.2 schema: `Units` with every attribute the
//! metric or imperial element requires; `Surface` holding `SourceData`
//! (`Boundaries`, `Breaklines`) before its `Definition surfType="TIN"`
//! (`Pnts` with 1-based `P id`s, `Faces` of three ids); `PlanFeatures` of
//! `PlanFeature`s whose `CoordGeom` is one `IrregularLine` (`Start`, `End`,
//! `PntList3D`). Points are written northing, easting, level.

use super::{fixed, Line, Prepared, Units};
use std::fmt::Write;

/// What the file says about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// `HH:MM:SS`.
    pub time: String,
    /// The writing program's version.
    pub version: String,
    /// Decimal places of coordinates.
    pub decimals: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { date: "2000-01-01".into(), time: "00:00:00".into(), version: String::new(), decimals: 4 }
    }
}

/// Text made safe for an attribute or element.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn units(units: Units) -> &'static str {
    match units {
        Units::Metre => r#"<Metric areaUnit="squareMeter" linearUnit="meter" volumeUnit="cubicMeter" temperatureUnit="celsius" pressureUnit="milliBars" angularUnit="decimal degrees" directionUnit="decimal degrees"/>"#,
        Units::Foot => r#"<Imperial areaUnit="squareFoot" linearUnit="foot" volumeUnit="cubicYard" temperatureUnit="fahrenheit" pressureUnit="inHG" angularUnit="decimal degrees" directionUnit="decimal degrees"/>"#,
        Units::UsSurveyFoot => r#"<Imperial areaUnit="squareFoot" linearUnit="USSurveyFoot" volumeUnit="cubicYard" temperatureUnit="fahrenheit" pressureUnit="inHG" angularUnit="decimal degrees" directionUnit="decimal degrees"/>"#,
    }
}

/// `N E Z` of a point.
fn nez(p: [f64; 3], d: usize) -> String {
    format!("{} {} {}", fixed(p[1], d), fixed(p[0], d), fixed(p[2], d))
}

/// A point list, the first point repeated last when `closed`.
fn list(points: &[[f64; 3]], closed: bool, d: usize) -> String {
    let mut all: Vec<String> = points.iter().map(|p| nez(*p, d)).collect();
    if closed {
        if let Some(first) = points.first() {
            all.push(nez(*first, d));
        }
    }
    all.join(" ")
}

fn plan_feature(out: &mut String, line: &Line, d: usize) {
    let last = if line.closed { line.points[0] } else { line.points[line.points.len() - 1] };
    let _ = writeln!(out, r#"    <PlanFeature name="{}">"#, escape(&line.name));
    out.push_str("      <CoordGeom>\n        <IrregularLine>\n");
    let _ = writeln!(out, "          <Start>{}</Start>", nez(line.points[0], d));
    let _ = writeln!(out, "          <End>{}</End>", nez(last, d));
    let _ = writeln!(out, "          <PntList3D>{}</PntList3D>", list(&line.points, line.closed, d));
    out.push_str("        </IrregularLine>\n      </CoordGeom>\n    </PlanFeature>\n");
}

/// The LandXML text of `design`.
pub fn write(design: &Prepared, options: &Options) -> String {
    let d = options.decimals;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        r#"<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.landxml.org/schema/LandXML-1.2 http://www.landxml.org/schema/LandXML-1.2/LandXML-1.2.xsd" version="1.2" date="{}" time="{}" readOnly="false" language="English">"#,
        escape(&options.date),
        escape(&options.time)
    );
    let _ = writeln!(out, "  <Units>\n    {}\n  </Units>", units(design.units));
    let _ = writeln!(out, r#"  <Project name="{}"/>"#, escape(&design.name));
    let _ = writeln!(out, r#"  <Application name="Open CAD Studio" version="{}"/>"#, escape(&options.version));
    if !design.surfaces.is_empty() {
        let _ = writeln!(out, r#"  <Surfaces name="{}">"#, escape(&design.name));
        for checked in &design.surfaces {
            let s = &checked.surface;
            let _ = writeln!(out, r#"    <Surface name="{}">"#, escape(&s.name));
            if !checked.boundaries.is_empty() || !s.breaklines.is_empty() {
                out.push_str("      <SourceData>\n");
                if !checked.boundaries.is_empty() {
                    out.push_str("        <Boundaries>\n");
                    let (mut outer, mut hole) = (0, 0);
                    for (ring, is_hole) in &checked.boundaries {
                        let (kind, n) = if *is_hole {
                            hole += 1;
                            ("void", hole)
                        } else {
                            outer += 1;
                            ("outer", outer)
                        };
                        let name = match (*is_hole, n) {
                            (false, 1) => s.name.clone(),
                            (false, n) => format!("{} {n}", s.name),
                            (true, n) => format!("{} hole {n}", s.name),
                        };
                        let _ = writeln!(
                            out,
                            r#"          <Boundary name="{}" bndType="{kind}" edgeTrim="true"><PntList3D>{}</PntList3D></Boundary>"#,
                            escape(&name),
                            list(ring, false, d)
                        );
                    }
                    out.push_str("        </Boundaries>\n");
                }
                if !s.breaklines.is_empty() {
                    out.push_str("        <Breaklines>\n");
                    for b in &s.breaklines {
                        let _ = writeln!(
                            out,
                            r#"          <Breakline name="{}" brkType="standard"><PntList3D>{}</PntList3D></Breakline>"#,
                            escape(&b.name),
                            list(&b.points, b.closed, d)
                        );
                    }
                    out.push_str("        </Breaklines>\n");
                }
                out.push_str("      </SourceData>\n");
            }
            out.push_str("      <Definition surfType=\"TIN\">\n        <Pnts>\n");
            for (k, p) in s.points.iter().enumerate() {
                let _ = writeln!(out, r#"          <P id="{}">{}</P>"#, k + 1, nez(*p, d));
            }
            out.push_str("        </Pnts>\n        <Faces>\n");
            for f in &s.faces {
                let _ = writeln!(out, "          <F>{} {} {}</F>", f[0] + 1, f[1] + 1, f[2] + 1);
            }
            out.push_str("        </Faces>\n      </Definition>\n    </Surface>\n");
        }
        out.push_str("  </Surfaces>\n");
    }
    if !design.lines.is_empty() {
        let _ = writeln!(out, r#"  <PlanFeatures name="{}">"#, escape(&design.name));
        for line in &design.lines {
            plan_feature(&mut out, line, d);
        }
        out.push_str("  </PlanFeatures>\n");
    }
    out.push_str("</LandXML>\n");
    out
}
