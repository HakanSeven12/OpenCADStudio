//! The machine-control export at survey coordinates (E 500,000 /
//! N 6,000,000): the checks, then each file written and read back.

use super::*;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A 4 x 4 grid of points 10 m apart from (E, N), level 100 + x/100, with
/// the middle cell left out (a hole): 9 cells less 1, 16 triangles.
fn grid() -> Surface {
    let mut points = Vec::new();
    for j in 0..4 {
        for i in 0..4 {
            let (x, y) = (10.0 * i as f64, 10.0 * j as f64);
            points.push([E + x, N + y, 100.0 + x / 100.0]);
        }
    }
    let mut faces = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            if (i, j) == (1, 1) {
                continue;
            }
            let a = j * 4 + i;
            faces.push([a, a + 1, a + 5]);
            faces.push([a, a + 5, a + 4]);
        }
    }
    let breakline = Line { name: "TOE".into(), layer: "DESIGN".into(), points: vec![[E, N, 100.0], [E + 30.0, N, 100.3]], ..Line::default() };
    Surface { name: "FSL".into(), layer: "SURFACES".into(), points, faces, breaklines: vec![breakline] }
}

fn line(name: &str, layer: &str, points: &[[f64; 2]]) -> Line {
    Line { name: name.into(), layer: layer.into(), points: points.iter().map(|p| [E + p[0], N + p[1], 50.0 + p[0] / 10.0]).collect(), ..Line::default() }
}

fn design() -> Design {
    Design {
        name: "Design 1".into(),
        units: Units::Metre,
        surfaces: vec![grid()],
        lines: vec![
            line("KB01", "KERB", &[[0.0, 0.0], [20.0, 0.0], [20.0, 5.0]]),
            line("SW1", "DRAINAGE", &[[0.0, 10.0], [5.0, 10.0]]),
        ],
    }
}

#[test]
fn a_clean_design_has_nothing_to_report() {
    let (prepared, findings) = prepare(&design());
    assert!(findings.is_clean(), "{findings:?}");
    let s = &prepared.surfaces[0];
    assert_eq!((s.surface.points.len(), s.surface.faces.len()), (16, 16));
    assert_eq!(s.boundaries.len(), 2, "the edge and the hole");
    let (outer, hole) = (&s.boundaries[0], &s.boundaries[1]);
    assert!(!outer.1 && hole.1, "outer loop first, then the hole");
    assert_eq!(outer.0.len(), 13, "12 edges, first point repeated");
    assert_eq!(hole.0.len(), 5, "4 edges, first point repeated");
    assert_eq!(outer.0.first(), outer.0.last());
    assert_eq!(hole.0.first(), hole.0.last());
}

#[test]
fn names_are_given_and_made_unique() {
    let mut d = design();
    d.lines.push(line("kb01", "KERB", &[[0.0, 20.0], [5.0, 20.0]]));
    d.lines.push(line("", "KERB", &[[0.0, 30.0], [5.0, 30.0]]));
    d.lines.push(line("  ", "KERB", &[[0.0, 40.0], [5.0, 40.0]]));
    let (prepared, findings) = prepare(&d);
    let names: Vec<&str> = prepared.lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["KB01", "SW1", "kb01_2", "Line 1", "Line 2"]);
    assert_eq!(findings.renamed.len(), 3);
    assert!(findings.renamed.contains(&("kb01".to_string(), "kb01_2".to_string())));
}

#[test]
fn bad_triangles_and_points_are_dropped_and_counted() {
    let mut d = design();
    let s = &mut d.surfaces[0];
    s.points.push([E + 5.0, N + 0.0, 100.0]); // 16: on the line 0-1 (a flat triangle)
    s.points.push([E + 99.0, N + 99.0, 1.0]); // 17: used by nothing
    s.points.push(s.points[3]); // 18: the same spot as point 3
    s.points.push([f64::NAN, N, 1.0]); // 19: no number
    s.faces.push([0, 16, 1]); // flat
    s.faces.push([0, 0, 1]); // twice one point
    s.faces.push([0, 1, 99]); // no point 99
    s.faces.push([0, 1, 19]); // a point with no number
    let (prepared, findings) = prepare(&d);
    assert_eq!(findings.flat_faces, 1);
    assert_eq!(findings.broken_faces, 2);
    assert_eq!(findings.bad_points, 1);
    assert_eq!(findings.merged_points, 1);
    assert_eq!(findings.unused_points, 3, "16, 17 and 19 (18 is merged)");
    assert_eq!(prepared.surfaces[0].surface.points.len(), 16);
    assert_eq!(prepared.surfaces[0].surface.faces.len(), 16);
}

#[test]
fn short_lines_are_left_out() {
    let mut d = design();
    d.lines.push(line("ONE", "KERB", &[[1.0, 1.0], [1.0, 1.0]]));
    let (prepared, findings) = prepare(&d);
    assert_eq!(findings.short_lines, ["ONE"]);
    assert_eq!(prepared.lines.len(), 2);
}

#[test]
fn a_line_ending_where_it_starts_is_closed() {
    let mut d = design();
    d.lines = vec![line("PIT", "DRAINAGE", &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]])];
    let (prepared, _) = prepare(&d);
    assert!(prepared.lines[0].closed);
    assert_eq!(prepared.lines[0].points.len(), 3);
}

#[test]
fn arcs_become_chords_within_the_mid_ordinate() {
    // A quarter circle turning left, radius 20 about (E + 50, N + 120),
    // from (E + 50, N + 100) level 50 to (E + 70, N + 120) level 51.
    let bulge = (std::f64::consts::PI / 8.0).tan();
    let v = [Vertex { point: [E + 50.0, N + 100.0, 50.0], bulge }, Vertex { point: [E + 70.0, N + 120.0, 51.0], bulge: 0.0 }];
    let points = chords(&v, 0.005);
    assert_eq!(points.first(), Some(&v[0].point));
    assert_eq!(points.last(), Some(&v[1].point));
    // Mid-ordinate 5 mm on radius 20: 2 acos(1 - 0.005/20) = 0.04472 rad a chord.
    assert_eq!(points.len(), 37, "36 chords of pi/2 / 0.04472");
    for (k, p) in points.iter().enumerate() {
        let r = ((p[0] - (E + 50.0)).powi(2) + (p[1] - (N + 120.0)).powi(2)).sqrt();
        assert!((r - 20.0).abs() < 1e-6, "point {k} off the circle: r = {r}");
    }
    for w in points.windows(2) {
        let c = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        assert!(20.0 - (20.0f64.powi(2) - (c / 2.0).powi(2)).sqrt() <= 0.005 + 1e-9);
    }
    assert!((points[18][2] - 50.5).abs() < 1e-9, "level half way at the middle chord point");
}

fn xml(text: &str) -> roxmltree::Document<'_> {
    roxmltree::Document::parse(text).expect("the LandXML parses")
}

fn landxml_of(d: &Design) -> String {
    let (prepared, _) = prepare(d);
    landxml::write(&prepared, &landxml::Options { date: "2026-12-13".into(), time: "10:00:00".into(), version: "1.0".into(), decimals: 4 })
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_whitespace().map(|v| v.parse().unwrap()).collect()
}

#[test]
fn the_landxml_reads_back() {
    let text = landxml_of(&design());
    let doc = xml(&text);
    let root = doc.root_element();
    assert_eq!(root.tag_name().name(), "LandXML");
    assert_eq!(root.tag_name().namespace(), Some("http://www.landxml.org/schema/LandXML-1.2"));
    assert_eq!(root.attribute("version"), Some("1.2"));
    assert_eq!(root.attribute("date"), Some("2026-12-13"));
    let find = |name: &'static str| doc.descendants().filter(move |n| n.has_tag_name(name));
    let metric = find("Metric").next().expect("metric units");
    assert_eq!(metric.attribute("linearUnit"), Some("meter"));

    let surface = find("Surface").next().unwrap();
    assert_eq!(surface.attribute("name"), Some("FSL"));
    let definition = find("Definition").next().unwrap();
    assert_eq!(definition.attribute("surfType"), Some("TIN"));
    // SourceData comes before Definition, as the schema orders them.
    let kids: Vec<&str> = surface.children().filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
    assert_eq!(kids, ["SourceData", "Definition"]);

    let points: Vec<(usize, Vec<f64>)> =
        find("P").map(|p| (p.attribute("id").unwrap().parse().unwrap(), numbers(p.text().unwrap()))).collect();
    assert_eq!(points.len(), 16);
    assert_eq!(points[0], (1, vec![N, E, 100.0]), "northing, easting, level");
    assert_eq!(points[3], (4, vec![N, E + 30.0, 100.3]));
    let ids: Vec<usize> = points.iter().map(|p| p.0).collect();
    let faces: Vec<Vec<f64>> = find("F").map(|f| numbers(f.text().unwrap())).collect();
    assert_eq!(faces.len(), 16);
    for f in &faces {
        assert_eq!(f.len(), 3);
        assert!(f.iter().all(|v| ids.contains(&(*v as usize))), "face {f:?} points at a missing point");
    }

    let boundaries: Vec<_> = find("Boundary").collect();
    assert_eq!(boundaries.len(), 2);
    assert_eq!(boundaries[0].attribute("bndType"), Some("outer"));
    assert_eq!(boundaries[0].attribute("name"), Some("FSL"));
    assert_eq!(boundaries[1].attribute("bndType"), Some("void"));
    for b in &boundaries {
        let v = numbers(b.descendants().find(|n| n.has_tag_name("PntList3D")).unwrap().text().unwrap());
        assert_eq!(v[..3], v[v.len() - 3..], "the boundary closes");
    }
    let breakline = find("Breakline").next().unwrap();
    assert_eq!(breakline.attribute("name"), Some("TOE"));
    assert_eq!(numbers(breakline.descendants().find(|n| n.has_tag_name("PntList3D")).unwrap().text().unwrap()), [N, E, 100.0, N, E + 30.0, 100.3]);

    let features: Vec<_> = find("PlanFeature").collect();
    let names: Vec<_> = features.iter().map(|f| f.attribute("name").unwrap()).collect();
    assert_eq!(names, ["KB01", "SW1"]);
    let kb = features[0].descendants().find(|n| n.has_tag_name("IrregularLine")).unwrap();
    let parts: Vec<&str> = kb.children().filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
    assert_eq!(parts, ["Start", "End", "PntList3D"]);
    let list = numbers(kb.descendants().find(|n| n.has_tag_name("PntList3D")).unwrap().text().unwrap());
    assert_eq!(list, [N, E, 50.0, N, E + 20.0, 52.0, N + 5.0, E + 20.0, 52.0]);
}

#[test]
fn landxml_names_are_escaped() {
    let mut d = design();
    d.lines[0].name = "A&B <\"1\">".into();
    let text = landxml_of(&d);
    let doc = xml(&text);
    assert!(doc.descendants().any(|n| n.attribute("name") == Some("A&B <\"1\">")));
}

#[test]
fn feet_are_written_as_imperial() {
    let mut d = design();
    d.units = Units::UsSurveyFoot;
    let text = landxml_of(&d);
    let doc = xml(&text);
    let imperial = doc.descendants().find(|n| n.has_tag_name("Imperial")).expect("imperial units");
    assert_eq!(imperial.attribute("linearUnit"), Some("USSurveyFoot"));
}

/// A DXF's `(code, value)` pairs.
fn pairs(text: &str) -> Vec<(i32, String)> {
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len() % 2, 0, "codes and values pair up");
    lines.chunks(2).map(|c| (c[0].trim().parse().expect("a group code"), c[1].to_string())).collect()
}

/// The entities: each `(type, its pairs)`; vertices fold into their polyline.
fn entities(text: &str) -> Vec<(String, Vec<(i32, String)>)> {
    let all = pairs(text);
    let start = all.iter().position(|p| p == &(2, "ENTITIES".to_string())).unwrap() + 1;
    let mut out: Vec<(String, Vec<(i32, String)>)> = Vec::new();
    for p in &all[start..] {
        match (p.0, p.1.as_str()) {
            (0, "ENDSEC") => break,
            (0, "VERTEX" | "SEQEND") => out.last_mut().unwrap().1.push(p.clone()),
            (0, kind) => out.push((kind.to_string(), Vec::new())),
            _ => out.last_mut().unwrap().1.push(p.clone()),
        }
    }
    out
}

fn dxf_of(d: &Design, options: &dxf::Options) -> String {
    let (prepared, _) = prepare(d);
    dxf::write(&prepared, options)
}

fn values(e: &[(i32, String)], code: i32) -> Vec<&str> {
    e.iter().filter(|p| p.0 == code).map(|p| p.1.as_str()).collect()
}

#[test]
fn the_dxf_reads_back() {
    let text = dxf_of(&design(), &dxf::Options::default());
    let all = pairs(&text);
    assert!(all.contains(&(1, "AC1009".into())));
    assert_eq!(all.last(), Some(&(0, "EOF".to_string())));
    let e = entities(&text);
    let polylines: Vec<_> = e.iter().filter(|x| x.0 == "POLYLINE").collect();
    assert_eq!(polylines.len(), 3, "KB01, SW1 and the TOE breakline");
    let layers: Vec<&str> = polylines.iter().map(|p| values(&p.1, 8)[0]).collect();
    assert_eq!(layers, ["KERB", "DRAINAGE", "DESIGN"], "the drawing's layers");
    let kb = &polylines[0].1;
    assert_eq!(values(kb, 70)[0], "8", "a 3D polyline");
    assert_eq!(values(kb, 10)[1..], [format!("{E:.4}"), format!("{:.4}", E + 20.0), format!("{:.4}", E + 20.0)]);
    assert_eq!(values(kb, 20)[1..], [format!("{N:.4}"), format!("{N:.4}"), format!("{:.4}", N + 5.0)]);
    assert_eq!(values(kb, 30)[1..], ["50.0000", "52.0000", "52.0000"]);
    assert!(values(kb, 1001).is_empty(), "no names without the option");
    assert_eq!(e.iter().filter(|x| x.0 == "3DFACE").count(), 16);
    let face = &e.iter().find(|x| x.0 == "3DFACE").unwrap().1;
    assert_eq!(values(face, 8), ["SURFACES"], "the surface's own layer");
    // Every layer used is in the layer table.
    let table: Vec<&str> = all.windows(2).filter(|w| w[0] == (0, "LAYER".into())).map(|w| w[1].1.as_str()).collect();
    for layer in ["0", "KERB", "DRAINAGE", "DESIGN", "SURFACES"] {
        assert!(table.contains(&layer), "layer {layer} missing from {table:?}");
    }
}

#[test]
fn with_string_names_each_line_carries_its_name() {
    let mut d = design();
    d.lines[1].name = "SW 1/A".into();
    d.lines[1].layer = "DRAINAGE LOT".into();
    let options = dxf::Options { name_tag: Some("LineName".into()), faces: false, decimals: 3 };
    let text = dxf_of(&d, &options);
    let all = pairs(&text);
    let apps: Vec<&str> = all.windows(2).filter(|w| w[0] == (0, "APPID".into())).map(|w| w[1].1.as_str()).collect();
    assert_eq!(apps, ["ACAD", "LineName"], "the name tag is registered");
    let e = entities(&text);
    assert_eq!(e.iter().filter(|x| x.0 == "3DFACE").count(), 0);
    let named: Vec<(&str, &str, &str)> = e
        .iter()
        .filter(|x| x.0 == "POLYLINE")
        .map(|p| (values(&p.1, 8)[0], values(&p.1, 1001)[0], values(&p.1, 1000)[0]))
        .collect();
    assert_eq!(
        named,
        [("KERB", "LineName", "KB01"), ("DRAINAGE LOT", "LineName", "SW 1/A"), ("DESIGN", "LineName", "TOE")],
        "the drawing's layers, name for name; the names as they are"
    );
    // The name comes before the first vertex, on the polyline itself.
    let kb = &e[0].1;
    let at = |code: i32| kb.iter().position(|p| p.0 == code).unwrap();
    assert!(at(1001) < kb.iter().position(|p| p == &(0, "VERTEX".to_string())).unwrap());
    assert_eq!(values(kb, 30)[1..], ["50.000", "52.000", "52.000"]);
}

#[test]
fn a_breakline_that_is_also_a_line_is_drawn_once() {
    let mut d = design();
    d.lines.push(Line { name: "TOE".into(), layer: "DESIGN".into(), points: d.surfaces[0].breaklines[0].points.clone(), ..Line::default() });
    let text = dxf_of(&d, &dxf::Options::default());
    assert_eq!(entities(&text).iter().filter(|x| x.0 == "POLYLINE").count(), 3);
}

#[test]
fn layers_keep_their_names_and_tags_keep_to_what_r12_takes() {
    assert_eq!(dxf::layer("DRAIN PIT"), "DRAIN PIT");
    assert_eq!(dxf::layer("A/B:C"), "A_B_C");
    assert_eq!(dxf::layer(""), "0");
    assert_eq!(dxf::symbol("DRAIN PIT"), "DRAIN_PIT");
    assert_eq!(dxf::symbol("KB-01$"), "KB-01$");
    assert_eq!(dxf::symbol("  "), "0");
}

/// A 12da archive read back: each string as `(model, name, closed, points)`.
fn strings_12da(text: &str) -> Vec<(String, String, bool, Vec<[f64; 3]>)> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let unquote = |s: &str| s.trim().trim_matches('"').to_string();
    let mut out = Vec::new();
    let mut model = String::new();
    let mut k = 0;
    while k < lines.len() {
        let line = lines[k];
        k += 1;
        if let Some(m) = line.strip_prefix("model ") {
            model = unquote(m);
        } else if line == "string super {" {
            let (mut name, mut closed, mut points) = (String::new(), false, Vec::new());
            while lines[k] != "}" {
                let inner = lines[k];
                k += 1;
                if let Some(n) = inner.strip_prefix("name") {
                    name = unquote(n);
                } else if let Some(c) = inner.strip_prefix("closed") {
                    closed = c.trim() == "1";
                } else if inner == "segment_visible_data {" {
                    while lines[k] != "}" {
                        assert!(lines[k].split_whitespace().all(|f| f == "1"), "every segment drawn");
                        k += 1;
                    }
                    k += 1;
                } else if inner == "data_3d {" {
                    while lines[k] != "}" {
                        let v: Vec<f64> = lines[k].split_whitespace().map(|v| v.parse().unwrap()).collect();
                        points.push([v[0], v[1], v[2]]);
                        k += 1;
                    }
                    k += 1;
                }
            }
            k += 1;
            out.push((model.clone(), name, closed, points));
        }
    }
    out
}

/// The `tin` blocks of a 12da archive read back: `(model, name, points,
/// triangles)`, the triangles as written (1-based).
fn tins_12da(text: &str) -> Vec<(String, String, Vec<[f64; 3]>, Vec<[usize; 3]>)> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let unquote = |s: &str| s.trim().trim_matches('"').to_string();
    let mut out = Vec::new();
    let mut model = String::new();
    let mut k = 0;
    while k < lines.len() {
        let block = lines[k];
        k += 1;
        if block != "model {" && block != "tin {" {
            continue;
        }
        let (mut name, mut points, mut triangles) = (String::new(), Vec::new(), Vec::new());
        while lines[k] != "}" {
            let inner = lines[k];
            k += 1;
            if let Some(n) = inner.strip_prefix("name") {
                name = unquote(n);
            } else if inner == "points {" || inner == "triangles {" {
                while lines[k] != "}" {
                    let v: Vec<&str> = lines[k].split_whitespace().collect();
                    if inner == "points {" {
                        points.push([v[0].parse().unwrap(), v[1].parse().unwrap(), v[2].parse().unwrap()]);
                    } else {
                        triangles.push([v[0].parse().unwrap(), v[1].parse().unwrap(), v[2].parse().unwrap()]);
                    }
                    k += 1;
                }
                k += 1;
            }
        }
        k += 1;
        if block == "model {" {
            model = name;
        } else {
            out.push((model.clone(), name, points, triangles));
        }
    }
    out
}

#[test]
fn the_12da_reads_back() {
    let mut d = design();
    d.lines[1].name = "SW \"1\"".into();
    d.lines[1].layer = "DRAINAGE LOT".into();
    d.lines.push(line("PIT", "DRAINAGE LOT", &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]));
    let (prepared, _) = prepare(&d);
    let text = da12::write(&prepared, &da12::Options::default());
    assert!(text.starts_with("null -999\n//"), "the archive's first line, then comments");
    let strings = strings_12da(&text);
    let got: Vec<(&str, &str, bool, usize)> = strings.iter().map(|s| (s.0.as_str(), s.1.as_str(), s.2, s.3.len())).collect();
    assert_eq!(
        got,
        [("KERB", "KB01", false, 3), ("DRAINAGE LOT", "SW '1'", false, 2), ("DRAINAGE LOT", "PIT", true, 3), ("DESIGN", "TOE", false, 2)],
        "one model per layer, names kept, the breakline in its own layer's model"
    );
    assert_eq!(strings[0].3, [[E, N, 50.0], [E + 20.0, N, 52.0], [E + 20.0, N + 5.0, 52.0]], "easting, northing, level");
    assert_eq!(text.matches("model \"DRAINAGE LOT\"").count(), 1, "a model is written once");
}

#[test]
fn the_12da_surface_reads_back() {
    let (prepared, _) = prepare(&design());
    let text = da12::write_tins(&prepared, &da12::Options::default()).expect("a surface to write");
    assert!(text.starts_with("null -999\n//"));
    let tins = tins_12da(&text);
    assert_eq!(tins.len(), 1);
    let (model, name, points, triangles) = &tins[0];
    assert_eq!((model.as_str(), name.as_str()), ("SURFACES", "FSL"), "the surface's layer is its model");
    assert_eq!((points.len(), triangles.len()), (16, 16));
    assert_eq!(points[0], [E, N, 100.0], "easting, northing, level");
    let s = &prepared.surfaces[0].surface;
    for (t, f) in triangles.iter().zip(&s.faces) {
        assert_eq!(*t, f.map(|v| v + 1), "triangles numbered from 1");
        assert!(t.iter().all(|&v| (1..=16).contains(&v)));
    }
    let mut no_surface = design();
    no_surface.surfaces.clear();
    let (prepared, _) = prepare(&no_surface);
    assert_eq!(da12::write_tins(&prepared, &da12::Options::default()), None);
}

#[test]
fn the_12da_holds_surface_and_lines_together() {
    let (prepared, _) = prepare(&design());
    let text = da12::write_one(&prepared, &da12::Options::default());
    assert_eq!(text.matches("null -999").count(), 1, "one archive");
    let tins = tins_12da(&text);
    assert_eq!(tins.len(), 1);
    assert_eq!((tins[0].1.as_str(), tins[0].2.len(), tins[0].3.len()), ("FSL", 16, 16));
    let strings = strings_12da(&text);
    let names: Vec<(&str, &str)> = strings.iter().map(|s| (s.0.as_str(), s.1.as_str())).collect();
    assert_eq!(names, [("KERB", "KB01"), ("DRAINAGE", "SW1"), ("DESIGN", "TOE")]);
    assert!(text.find("tin {").unwrap() < text.find("string super {").unwrap(), "the surface first");
    assert_eq!(text, {
        let lines = da12::write(&prepared, &da12::Options::default());
        let tin = da12::write_tins(&prepared, &da12::Options::default()).unwrap();
        let head = lines.find("\nmodel ").unwrap();
        format!("{}{}", tin, &lines[head..])
    }, "the same parts as the separate archives");
}

#[test]
fn a_lines_own_string_name_is_written_as_it_is_even_when_repeated() {
    let own = |name: &str, x: f64| Line { own_name: true, ..line(name, "FSL", &[[x, 0.0], [x, 10.0]]) };
    let design = Design { lines: vec![own("ES10", 0.0), own("ES10", 5.0), line("FSL", "FSL", &[[9.0, 0.0], [9.0, 9.0]]), line("FSL", "FSL", &[[12.0, 0.0], [12.0, 9.0]])], ..Design::default() };
    let (prepared, _) = prepare(&design);
    let names: Vec<&str> = prepared.lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["ES10", "ES10", "FSL", "FSL_2"]);
}
