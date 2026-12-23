//! The `<Alignments>` of a LandXML file, with their profiles: intersection
//! points with their radii and spiral lengths where the file's lines and
//! curves are tangent, and arcs through their own points where they are not.

use crate::alignment_in::{Alignment, Corner, Crest, Profile, StationEquation};
use roxmltree::Node;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alignments {
    pub alignments: Vec<Alignment>,
    /// What was left out, with how many of each.
    pub skipped: BTreeMap<String, usize>,
    /// What was read but should be looked at.
    pub notes: Vec<String>,
}

pub type P = [f64; 2];

/// A line, an arc or a spiral of a horizontal alignment, as a design file
/// or a drawing gives it: the pieces [`horizontal`] turns into vertices and
/// corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Element {
    Line(P, P),
    Arc { start: P, end: P, centre: P, clockwise: bool },
    Spiral { length: f64, start: P, end: P },
}

impl Element {
    fn ends(&self) -> (P, P) {
        match *self {
            Element::Line(a, b) | Element::Arc { start: a, end: b, .. } | Element::Spiral { start: a, end: b, .. } => (a, b),
        }
    }
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &'a str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.is_element() && c.tag_name().name() == tag)
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_whitespace().filter_map(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite()).collect()
}

fn number(node: Node, attribute: &str) -> Option<f64> {
    node.attribute(attribute)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A point child of an element, northing first in the file.
fn point(node: Node, tag: &str) -> Option<P> {
    match numbers(child(node, tag)?.text()?).as_slice() {
        [n, e, ..] => Some([*e, *n]),
        _ => None,
    }
}

fn element(node: Node) -> Result<Element, &'static str> {
    let bad = "alignment with geometry it cannot read";
    let (start, end) = (point(node, "Start").ok_or(bad)?, point(node, "End").ok_or(bad)?);
    match node.tag_name().name() {
        "Line" => Ok(Element::Line(start, end)),
        "Curve" => {
            let clockwise = match node.attribute("rot") {
                Some("cw") => true,
                Some("ccw") => false,
                _ => return Err("alignment with a curve that does not say which way it turns"),
            };
            if node.attribute("crvType").is_some_and(|t| t != "arc") {
                return Err("alignment with a chord-defined curve");
            }
            Ok(Element::Arc { start, end, centre: point(node, "Center").ok_or(bad)?, clockwise })
        }
        "Spiral" => {
            if node.attribute("spiType").is_some_and(|t| !t.eq_ignore_ascii_case("clothoid")) {
                return Err("alignment with a spiral that is not a clothoid");
            }
            let length = number(node, "length").filter(|l| *l > 0.0).ok_or(bad)?;
            Ok(Element::Spiral { length, start, end })
        }
        _ => Err(bad),
    }
}

fn distance(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Where the straight through `a` and `b` meets the one through `c` and `d`,
/// with the angle turned from the first to the second (left positive).
fn intersection(a: P, b: P, c: P, d: P) -> Option<(P, f64)> {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let cross = u[0] * v[1] - u[1] * v[0];
    let turn = cross.atan2(u[0] * v[0] + u[1] * v[1]);
    if turn.abs() < 1e-9 || turn.abs() > std::f64::consts::PI - 1e-6 {
        return None;
    }
    let t = ((c[0] - a[0]) * v[1] - (c[1] - a[1]) * v[0]) / cross;
    Some(([a[0] + u[0] * t, a[1] + u[1] * t], turn))
}

/// The middle of an arc.
fn middle(start: P, end: P, centre: P, clockwise: bool) -> P {
    let angle = |p: P| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let tau = std::f64::consts::TAU;
    let sweep = if clockwise { (angle(start) - angle(end)).rem_euclid(tau) } else { (angle(end) - angle(start)).rem_euclid(tau) };
    let at = angle(start) + if clockwise { -sweep } else { sweep } / 2.0;
    let r = distance(centre, start);
    [centre[0] + r * at.cos(), centre[1] + r * at.sin()]
}

/// How far a tangent point may stand from where the radius puts it before
/// the curve counts as not tangent to the straights beside it.
const TANGENT_TOLERANCE: f64 = 0.005;

/// The vertices, the middle of the first segment where that is an arc, and
/// the corners.
pub type Horizontal = (Vec<P>, Option<P>, Vec<Corner>);

/// The vertices and corners of a run of lines, arcs and spirals: an arc or
/// a spiral, arc, spiral between two straights becomes a corner at their
/// intersection; other arcs are arcs through their own middle.
pub fn horizontal(elements: &[Element]) -> Result<Horizontal, &'static str> {
    let spirals = "alignment with spirals that are not a spiral, curve, spiral between two straights";
    match elements.first() {
        None => return Err("alignment with no horizontal geometry"),
        Some(Element::Spiral { .. }) => return Err(spirals),
        _ => {}
    }
    for w in elements.windows(2) {
        if distance(w[0].ends().1, w[1].ends().0) > TANGENT_TOLERANCE {
            return Err("alignment with a gap between its elements");
        }
    }
    let mut vertices = vec![elements[0].ends().0];
    // One per vertex after the first; the last is dropped at the end.
    let mut corners: Vec<Corner> = Vec::new();
    // Curves before the first line are arcs through their own points.
    let mut first_arc = None;
    let mut k = 0;
    while let Some(Element::Arc { start, end, centre, clockwise }) = elements.get(k) {
        let mid = middle(*start, *end, *centre, *clockwise);
        match corners.last_mut() {
            None => first_arc = Some(mid),
            Some(before) => *before = Corner::ArcToNext { mid },
        }
        vertices.push(*end);
        corners.push(Corner::Sharp);
        k += 1;
    }
    if matches!(elements.get(k), Some(Element::Spiral { .. })) {
        return Err(spirals);
    }
    while k < elements.len() {
        let Element::Line(a, b) = elements[k] else { unreachable!("every run of curves is taken with the line before it") };
        let mut next = k + 1;
        while next < elements.len() && !matches!(elements[next], Element::Line(..)) {
            next += 1;
        }
        let curves = &elements[k + 1..next];
        let after = match elements.get(next) {
            Some(Element::Line(c, d)) => Some((*c, *d)),
            _ => None,
        };
        let at_ip = after.and_then(|(c, d)| {
            let (ip, turn) = intersection(a, b, c, d)?;
            match curves {
                [Element::Arc { start, centre, clockwise, .. }] if *clockwise == (turn < 0.0) => {
                    let radius = distance(*centre, *start);
                    let tangent = radius * (turn.abs() / 2.0).tan();
                    let fits = (distance(ip, *start) - tangent).abs() < TANGENT_TOLERANCE && (distance(ip, c) - tangent).abs() < TANGENT_TOLERANCE;
                    fits.then_some((ip, Corner::Arc(radius)))
                }
                [Element::Spiral { length: spiral_in, .. }, Element::Arc { start, centre, clockwise, .. }, Element::Spiral { length: spiral_out, .. }] if *clockwise == (turn < 0.0) => {
                    Some((ip, Corner::Spiral { spiral_in: *spiral_in, radius: distance(*centre, *start), spiral_out: *spiral_out }))
                }
                _ => None,
            }
        });
        match at_ip {
            Some((ip, corner)) => {
                vertices.push(ip);
                corners.push(corner);
            }
            None => {
                vertices.push(b);
                corners.push(Corner::Sharp);
                for curve in curves {
                    let Element::Arc { start, end, centre, clockwise } = curve else { return Err(spirals) };
                    *corners.last_mut().expect("just pushed") = Corner::ArcToNext { mid: middle(*start, *end, *centre, *clockwise) };
                    vertices.push(*end);
                    corners.push(Corner::Sharp);
                }
            }
        }
        if next == elements.len() && curves.is_empty() {
            break;
        }
        if after.is_none() {
            return Ok(finished(vertices, first_arc, corners));
        }
        k = next;
    }
    Ok(finished(vertices, first_arc, corners))
}

fn finished(vertices: Vec<P>, first_arc: Option<P>, mut corners: Vec<Corner>) -> Horizontal {
    corners.pop();
    (vertices, first_arc, corners)
}

fn profile(node: Node, name: String) -> Option<Profile> {
    let mut pvis = Vec::new();
    let mut curves = Vec::new();
    for c in node.children().filter(Node::is_element) {
        let size = |attribute| number(c, attribute).map(f64::abs);
        let curve = match c.tag_name().name() {
            "PVI" => Crest::None,
            "ParaCurve" => match size("length")? {
                l if l > 0.0 => Crest::Length(l),
                _ => Crest::None,
            },
            "UnsymParaCurve" => Crest::Asymmetric { before: size("lengthIn").filter(|l| *l > 0.0)?, after: size("lengthOut").filter(|l| *l > 0.0)? },
            "CircCurve" => Crest::Circular(size("radius").filter(|r| *r > 0.0)?),
            "Feature" => continue,
            _ => return None,
        };
        match numbers(c.text()?).as_slice() {
            [station, level] => pvis.push([*station, *level]),
            _ => return None,
        }
        curves.push(curve);
    }
    if pvis.len() < 2 || pvis.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return None;
    }
    curves.pop();
    curves.remove(0);
    Some(Profile { name, pvis, curves })
}

/// Reads the alignments of a LandXML text. A text without any is empty.
pub fn read(xml: &str) -> Result<Alignments, String> {
    let document = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut out = Alignments::default();
    for node in document.descendants().filter(|n| n.is_element() && n.tag_name().name() == "Alignment" && n.parent_element().is_some_and(|p| p.tag_name().name() == "Alignments")) {
        let name = node.attribute("name").unwrap_or("").trim().to_string();
        let elements: Result<Vec<Element>, &str> = child(node, "CoordGeom")
            .into_iter()
            .flat_map(|g| g.children().filter(|c| c.is_element() && c.tag_name().name() != "Feature"))
            .map(element)
            .collect();
        let (vertices, first_arc, corners) = match elements.and_then(|e| horizontal(&e)) {
            Ok(h) => h,
            Err(why) => {
                *out.skipped.entry(why.to_string()).or_insert(0) += 1;
                continue;
            }
        };
        let start_chainage = number(node, "staStart").unwrap_or(0.0);
        let mut equations: Vec<StationEquation> = Vec::new();
        for e in node.children().filter(|c| c.is_element() && c.tag_name().name() == "StaEquation") {
            match (number(e, "staInternal"), number(e, "staAhead")) {
                (Some(internal), Some(ahead)) => equations.push(StationEquation { along: internal - start_chainage, ahead, increasing: e.attribute("staIncrement") != Some("decreasing") }),
                _ => out.notes.push(format!("alignment \"{name}\": a station equation could not be read")),
            }
        }
        equations.sort_by(|a, b| a.along.total_cmp(&b.along));
        let mut profiles = Vec::new();
        for p in node.children().filter(|c| c.is_element() && c.tag_name().name() == "Profile") {
            for design in p.children().filter(|c| c.is_element() && c.tag_name().name() == "ProfAlign") {
                let label = design.attribute("name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&name).to_string();
                match profile(design, label.clone()) {
                    Some(p) => profiles.push(p),
                    None => out.notes.push(format!("alignment \"{name}\": the profile \"{label}\" could not be read")),
                }
            }
        }
        out.alignments.push(Alignment { name, start_chainage, equations, vertices, first_arc, corners, profiles });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: f64 = 500000.0;
    const N: f64 = 6000000.0;

    /// `N E` text of a point given east and north of the test origin.
    fn ne(e: f64, n: f64) -> String {
        format!("{:.9} {:.9}", N + n, E + e)
    }

    fn line(a: P, b: P) -> String {
        format!("<Line><Start>{}</Start><End>{}</End></Line>", ne(a[0], a[1]), ne(b[0], b[1]))
    }

    fn curve(rot: &str, a: P, centre: P, b: P) -> String {
        format!("<Curve rot=\"{rot}\"><Start>{}</Start><Center>{}</Center><End>{}</End></Curve>", ne(a[0], a[1]), ne(centre[0], centre[1]), ne(b[0], b[1]))
    }

    fn spiral(a: P, b: P) -> String {
        format!("<Spiral length=\"60\" spiType=\"clothoid\"><Start>{}</Start><End>{}</End></Spiral>", ne(a[0], a[1]), ne(b[0], b[1]))
    }

    fn file(attributes: &str, geometry: &str, rest: &str) -> Alignments {
        read(&format!(
            "<?xml version=\"1.0\"?><LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\"><Alignments>
             <Alignment name=\"MC01\" {attributes}><CoordGeom>{geometry}</CoordGeom>{rest}</Alignment></Alignments></LandXML>"
        ))
        .unwrap()
    }

    fn only(got: &Alignments) -> &Alignment {
        assert!(got.skipped.is_empty() && got.notes.is_empty() && got.alignments.len() == 1, "{got:?}");
        &got.alignments[0]
    }

    fn at(got: P, east: f64, north: f64) {
        assert!(distance(got, [E + east, N + north]) < 1e-4, "{got:?} is not {east}, {north}");
    }

    #[test]
    fn a_straight_is_its_two_ends() {
        let got = file("", &line([0.0, 0.0], [0.0, 300.0]), "");
        let a = only(&got);
        assert_eq!((a.name.as_str(), a.start_chainage, a.vertices.len(), a.corners.len()), ("MC01", 0.0, 2, 0));
        at(a.vertices[0], 0.0, 0.0);
        at(a.vertices[1], 0.0, 300.0);
    }

    #[test]
    fn a_tangent_curve_right_is_its_radius_at_the_intersection_point() {
        let g = line([0.0, 0.0], [0.0, 50.0]) + &curve("cw", [0.0, 50.0], [50.0, 50.0], [50.0, 100.0]) + &line([50.0, 100.0], [100.0, 100.0]);
        let got = file("", &g, "");
        let a = only(&got);
        assert_eq!(a.vertices.len(), 3);
        at(a.vertices[1], 0.0, 100.0);
        at(a.vertices[2], 100.0, 100.0);
        let [Corner::Arc(r)] = a.corners[..] else { panic!("{a:?}") };
        assert!((r - 50.0).abs() < 1e-4);
    }

    #[test]
    fn a_tangent_curve_left_is_its_radius_at_the_intersection_point() {
        let g = line([0.0, 0.0], [0.0, 50.0]) + &curve("ccw", [0.0, 50.0], [-50.0, 50.0], [-50.0, 100.0]) + &line([-50.0, 100.0], [-100.0, 100.0]);
        let got = file("", &g, "");
        let a = only(&got);
        at(a.vertices[1], 0.0, 100.0);
        at(a.vertices[2], -100.0, 100.0);
        let [Corner::Arc(r)] = a.corners[..] else { panic!("{a:?}") };
        assert!((r - 50.0).abs() < 1e-4);
    }

    #[test]
    fn a_spiral_curve_spiral_is_one_corner_at_the_intersection_point() {
        let (ts, sc) = ([0.0, 169.5101757573538], [1.9985718817937719, 229.450203528847]);
        let (cs, st) = ([270.549796471153, 498.0014281182062], [330.4898242426462, 500.0]);
        let g = line([0.0, 0.0], ts) + &spiral(ts, sc) + &curve("cw", sc, [300.499857, 199.500185], cs) + &spiral(cs, st) + &line(st, [500.0, 500.0]);
        let got = file("", &g, "");
        let a = only(&got);
        at(a.vertices[1], 0.0, 500.0);
        let [Corner::Spiral { spiral_in, radius, spiral_out }] = a.corners[..] else { panic!("{a:?}") };
        assert_eq!((spiral_in, spiral_out), (60.0, 60.0));
        assert!((radius - 300.0).abs() < 0.01, "{radius}");
    }

    #[test]
    fn start_chainage_and_a_profile_keep_their_stations() {
        let got = file(
            "staStart=\"1000\"",
            &line([0.0, 0.0], [0.0, 500.0]),
            "<Profile><ProfAlign name=\"FSL\"><PVI>1000 10</PVI><ParaCurve length=\"80\">1200 12</ParaCurve><PVI>1450 9.5</PVI></ProfAlign></Profile>",
        );
        let a = only(&got);
        assert_eq!(a.start_chainage, 1000.0);
        assert_eq!(a.profiles, [Profile { name: "FSL".into(), pvis: vec![[1000.0, 10.0], [1200.0, 12.0], [1450.0, 9.5]], curves: vec![Crest::Length(80.0)] }]);
    }

    #[test]
    fn asymmetric_and_circular_vertical_curves_keep_their_sizes() {
        let got = file(
            "",
            &line([0.0, 0.0], [0.0, 500.0]),
            "<Profile><ProfAlign><PVI>0 10</PVI><UnsymParaCurve lengthIn=\"40\" lengthOut=\"60\">150 12</UnsymParaCurve><CircCurve radius=\"2000\">350 9</CircCurve><PVI>500 11</PVI></ProfAlign></Profile>",
        );
        assert_eq!(only(&got).profiles[0].curves, [Crest::Asymmetric { before: 40.0, after: 60.0 }, Crest::Circular(2000.0)]);
    }

    #[test]
    fn a_curve_that_is_not_tangent_keeps_its_own_ends() {
        let g = line([0.0, 0.0], [0.0, 80.0]) + &curve("cw", [0.0, 80.0], [50.0, 80.0], [50.0, 130.0]) + &line([50.0, 130.0], [100.0, 100.0]);
        let got = file("", &g, "");
        let a = &got.alignments[0];
        assert_eq!(a.vertices.len(), 4);
        let Corner::ArcToNext { mid } = a.corners[0] else { panic!("{a:?}") };
        let off = 50.0 / 2f64.sqrt();
        assert!(distance(mid, [E + 50.0 - off, N + 80.0 + off]) < 1e-6);
        assert_eq!(a.corners[1], Corner::Sharp);
    }

    #[test]
    fn a_compound_curve_is_two_arcs_and_one_may_end_the_alignment() {
        let off = 50.0 / 2f64.sqrt();
        let m = [50.0 - off, 50.0 + off];
        let g = line([0.0, 0.0], [0.0, 50.0]) + &curve("cw", [0.0, 50.0], [50.0, 50.0], m) + &curve("cw", m, [50.0, 50.0], [50.0, 100.0]);
        let a = file("", &g, "").alignments.remove(0);
        assert_eq!((a.vertices.len(), a.corners.len()), (4, 2));
        assert!(a.corners.iter().all(|c| matches!(c, Corner::ArcToNext { .. })));
    }

    #[test]
    fn station_equations_are_distances_along() {
        let got = file("staStart=\"1000\"", &line([0.0, 0.0], [0.0, 500.0]), "<StaEquation staInternal=\"1300\" staBack=\"1300\" staAhead=\"2000\"/>");
        assert_eq!(got.alignments[0].equations, [StationEquation { along: 300.0, ahead: 2000.0, increasing: true }]);
    }

    #[test]
    fn what_cannot_be_set_out_is_left_out_and_counted() {
        let g = line([0.0, 0.0], [0.0, 169.5]) + &spiral([0.0, 169.5], [2.0, 229.45]);
        assert_eq!(file("", &g, "").skipped.keys().collect::<Vec<_>>(), ["alignment with spirals that are not a spiral, curve, spiral between two straights"]);
        let g = spiral([0.0, 169.5], [2.0, 229.45]) + &line([2.0, 229.45], [20.0, 500.0]);
        assert_eq!(file("", &g, "").skipped.keys().collect::<Vec<_>>(), ["alignment with spirals that are not a spiral, curve, spiral between two straights"]);
    }

    #[test]
    fn an_alignment_may_start_on_a_curve() {
        let g = curve("cw", [0.0, 0.0], [50.0, 0.0], [50.0, 50.0]) + &line([50.0, 50.0], [150.0, 50.0]);
        let got = file("", &g, "");
        let a = only(&got);
        assert_eq!(a.vertices.len(), 3);
        let off = 50.0 / 2f64.sqrt();
        at(a.first_arc.unwrap(), 50.0 - off, off);
        assert_eq!(a.corners, [Corner::Sharp]);
    }

    #[test]
    fn an_alignment_may_be_curves_only() {
        let off = 50.0 / 2f64.sqrt();
        let m = [50.0 - off, off];
        let one = file("", &curve("cw", [0.0, 0.0], [50.0, 0.0], [50.0, 50.0]), "");
        assert_eq!((only(&one).vertices.len(), only(&one).corners.len(), only(&one).first_arc.is_some()), (2, 0, true));
        let two = file("", &(curve("cw", [0.0, 0.0], [50.0, 0.0], m) + &curve("cw", m, [50.0, 0.0], [50.0, 50.0])), "");
        let a = only(&two);
        assert!(a.first_arc.is_some() && matches!(a.corners[..], [Corner::ArcToNext { .. }]), "{a:?}");
    }

    #[test]
    fn a_file_with_no_alignments_is_empty() {
        assert_eq!(read("<LandXML><CgPoints/></LandXML>").unwrap(), Alignments::default());
    }
}
