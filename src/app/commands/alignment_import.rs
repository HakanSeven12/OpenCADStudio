//! Alignments read from a design file into the drawing: an alignment each, with its profiles as layout profiles.

use document::classes::aec::civil as c3d;
use document::types::Vector2;
use document::EntityType;
use ocs_survey::alignment_in::{Alignment, Corner, Crest};

#[derive(Default)]
pub(crate) struct Made {
    /// The alignments and profiles added.
    pub handles: Vec<document::Handle>,
    pub alignments: usize,
    pub profiles: usize,
}

/// Adds `alignments`, each on the layer `layer` gives it (which must exist).
/// A name the drawing already has is numbered. A part that could not be made
/// is described in `errors`.
pub(crate) fn add_all(doc: &mut document::CadDocument, alignments: &[Alignment], layer: impl Fn(&Alignment) -> String, errors: &mut Vec<String>) -> Made {
    let mut named: Vec<String> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.alignment_name().map(|n| n.to_lowercase()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let mut out = Made::default();
    for a in alignments {
        let base = if a.name.is_empty() { "Alignment".to_string() } else { a.name.clone() };
        let mut name = base.clone();
        let mut k = 2;
        while named.contains(&name.to_lowercase()) {
            name = format!("{base} ({k})");
            k += 1;
        }
        let made = add_alignment(doc, a, &name, &layer(a), errors);
        if !made.is_empty() {
            named.push(name.to_lowercase());
            out.alignments += 1;
            out.profiles += made.len() - 1;
            out.handles.extend(made);
        }
    }
    out
}

/// The alignment's vertices, the middle of its first segment where that is
/// an arc, and its corners, as the drawing can hold them.
fn writable(a: &Alignment) -> (Vec<[f64; 2]>, Option<[f64; 2]>, Vec<Corner>) {
    let Some(mid) = a.first_arc else {
        let (vertices, corners) = without_flat_arcs(&a.vertices, &a.corners);
        return (vertices, None, corners);
    };
    // A vertex ahead of the first puts the first arc among the inner ones.
    let mut vertices = vec![a.vertices[0]];
    vertices.extend(&a.vertices);
    let mut corners = vec![Corner::ArcToNext { mid }];
    corners.extend(&a.corners);
    let (mut vertices, mut corners) = without_flat_arcs(&vertices, &corners);
    vertices.remove(0);
    match corners.remove(0) {
        Corner::ArcToNext { mid } => (vertices, Some(mid), corners),
        _ => (vertices, None, corners),
    }
}

/// The vertices and corners as the drawing can hold them. An arc so short
/// and gentle that the writer takes it for a straight line (its test grows
/// with the coordinates, so on a map grid a metre of arc can fail it)
/// becomes chords within half a millimetre of it.
fn without_flat_arcs(vertices: &[[f64; 2]], corners: &[Corner]) -> (Vec<[f64; 2]>, Vec<Corner>) {
    let scale = vertices.iter().map(|p| p[0].abs().max(p[1].abs())).fold(1.0, f64::max);
    let (mut out, mut kept) = (Vec::with_capacity(vertices.len()), Vec::with_capacity(corners.len()));
    for (k, p) in vertices.iter().enumerate() {
        out.push(*p);
        if k == 0 || k + 1 == vertices.len() {
            continue;
        }
        let corner = corners[k - 1];
        let Corner::ArcToNext { mid } = corner else {
            kept.push(corner);
            continue;
        };
        let b = vertices[k + 1];
        let (u, v) = ([b[0] - p[0], b[1] - p[1]], [mid[0] - p[0], mid[1] - p[1]]);
        let cross = u[0] * v[1] - u[1] * v[0];
        if cross.abs() > 2e-9 * scale {
            kept.push(corner);
            continue;
        }
        kept.push(Corner::Sharp);
        let chord = u[0].hypot(u[1]);
        let sagitta = cross.abs() / chord;
        let pieces = (sagitta / 0.0005).sqrt().ceil().max(1.0) as usize;
        // The arc's points by its offset from the chord, which keeps its
        // precision where the centre of so flat an arc would not.
        let half = chord / 2.0;
        let normal = [-u[1] / chord, u[0] / chord];
        let side = -cross.signum();
        let radius = (half * half + sagitta * sagitta) / (2.0 * sagitta.max(1e-15));
        for n in 1..pieces {
            let t = (2.0 * n as f64 / pieces as f64 - 1.0) * half;
            let rise = sagitta - t * t / (radius + (radius * radius - t * t).max(0.0).sqrt());
            out.push([p[0] + u[0] * (t + half) / chord - side * normal[0] * rise, p[1] + u[1] * (t + half) / chord - side * normal[1] * rise]);
            kept.push(Corner::Sharp);
        }
    }
    (out, kept)
}

/// Where, along the alignment, the equation that gives an alignment with
/// station equations its start chainage stands: the writer refuses one at
/// the very start.
const START_EQUATION_AT: f64 = 0.001;

/// One alignment into the drawing, with its profile. Returns
/// what was added; a part that could not be made is described in `errors`.
fn add_alignment(doc: &mut document::CadDocument, a: &Alignment, name: &str, layer: &str, errors: &mut Vec<String>) -> Vec<document::Handle> {
    let v2 = |p: &[f64; 2]| Vector2::new(p[0], p[1]);
    let (points, first, corners) = writable(a);
    let first = first.map_or(c3d::VertexCurve::None, |mid| c3d::VertexCurve::FixedArc { mid: v2(&mid) });
    let vertices: Vec<Vector2> = points.iter().map(v2).collect();
    let curves: Vec<c3d::VertexCurve> = corners
        .iter()
        .map(|c| match *c {
            Corner::Sharp => c3d::VertexCurve::None,
            Corner::Arc(radius) => c3d::VertexCurve::Arc(radius),
            Corner::Spiral { spiral_in, radius, spiral_out } => c3d::VertexCurve::SpiralCurveSpiral { spiral_in, radius, spiral_out },
            Corner::ArcToNext { mid } => c3d::VertexCurve::FixedArc { mid: v2(&mid) },
        })
        .collect();
    // `add_station_equations` writes the alignment again from station 0, so
    // one that has equations starts there, with its start chainage as one
    // more equation.
    let start = if a.equations.is_empty() { a.start_chainage } else { 0.0 };
    let h = match c3d::add_alignment_with_curves_at(doc, name, start, &vertices, first, &curves, Some(layer)) {
        Ok(h) => h,
        Err(e) => {
            errors.push(format!("alignment \"{}\": {e}", a.name));
            return Vec::new();
        }
    };
    let mut made = vec![h];
    let mut equations: Vec<(f64, f64, bool)> = a.equations.iter().map(|e| (e.along, e.ahead, e.increasing)).collect();
    if !equations.is_empty() && a.start_chainage != 0.0 {
        equations.insert(0, (START_EQUATION_AT, a.start_chainage + START_EQUATION_AT, true));
    }
    if !equations.is_empty() {
        if let Err(e) = c3d::add_station_equations(doc, h, &equations) {
            errors.push(format!("alignment \"{}\" has no station equations: {e}", a.name));
        }
    }
    for profile in &a.profiles {
        // A profile's stations count as the alignment's do, from its start station.
        let shift = a.start_chainage - start;
        let pvis: Vec<Vector2> = profile.pvis.iter().map(|p| Vector2::new(p[0] - shift, p[1])).collect();
        let curves: Vec<c3d::VerticalCurve> = profile
            .curves
            .iter()
            .map(|c| match *c {
                Crest::None => c3d::VerticalCurve::None,
                Crest::Length(l) => c3d::VerticalCurve::Parabola(l),
                Crest::Asymmetric { before, after } => c3d::VerticalCurve::Asymmetric { before, after },
                Crest::Circular(r) => c3d::VerticalCurve::Circular(r),
            })
            .collect();
        match c3d::add_profile_with_curves(doc, h, if profile.name == a.name { name } else { &profile.name }, &pvis, &curves, Some(layer)) {
            Ok(p) => made.push(p),
            Err(e) => errors.push(format!("alignment \"{}\", profile \"{}\": {e}", a.name, profile.name)),
        }
    }
    made
}


#[cfg(test)]
mod tests {
    use super::*;

    const E: f64 = 500000.0;
    const N: f64 = 6000000.0;

    /// `N E` text of a point given east and north of `origin`.
    fn ne(p: [f64; 2], north: f64) -> String {
        format!("{:.9} {:.9}", north + p[1], E + p[0])
    }

    fn line(a: [f64; 2], b: [f64; 2], north: f64) -> String {
        format!("<Line><Start>{}</Start><End>{}</End></Line>", ne(a, north), ne(b, north))
    }

    fn curve(rot: &str, a: [f64; 2], centre: [f64; 2], b: [f64; 2], north: f64) -> String {
        format!("<Curve rot=\"{rot}\"><Start>{}</Start><Center>{}</Center><End>{}</End></Curve>", ne(a, north), ne(centre, north), ne(b, north))
    }

    fn imported(start: f64, geometry: &str, profile: &str) -> (document::Document, Vec<document::Handle>) {
        let xml = format!("<LandXML><Alignments><Alignment name=\"MC01\" staStart=\"{start}\"><CoordGeom>{geometry}</CoordGeom>{profile}</Alignment></Alignments></LandXML>");
        let read = ocs_survey::landxml_read::read(&xml).unwrap();
        assert!(read.skipped.is_empty() && read.notes.is_empty(), "{read:?}");
        let mut doc = document::Document::new();
        doc.layers.add(document::tables::Layer::new("ROADS")).ok();
        let handle = doc.allocate_handle();
        doc.layers.get_mut("ROADS").unwrap().handle = handle;
        let mut errors = Vec::new();
        let made = add_all(&mut doc, &read.alignments, |_| "ROADS".to_string(), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        (doc, made.handles)
    }

    fn at_north(doc: &document::Document, h: document::Handle, chainage: f64, north: f64) -> [f64; 2] {
        let r = crate::app::civil_query::civil_station_offset(doc, &serde_json::json!({ "handle": format!("{:X}", h.value()), "station": chainage }));
        assert_eq!(r["ok"], true, "{r}");
        [r["point"][0].as_f64().unwrap() - E, r["point"][1].as_f64().unwrap() - north]
    }

    fn at(doc: &document::Document, h: document::Handle, chainage: f64) -> [f64; 2] {
        at_north(doc, h, chainage, N)
    }

    fn close(got: [f64; 2], want: [f64; 2]) {
        assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 0.002, "{got:?} is not {want:?}");
    }

    fn arch(doc: &document::Document, h: document::Handle) -> &document::classes::ToolsetEntity {
        doc.entities()
            .find_map(|e| match e {
                EntityType::Extended(x) if x.common.handle == h => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => Some(a),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn a_straight_runs_at_its_chainages() {
        let (doc, made) = imported(0.0, &line([0.0, 0.0], [0.0, 300.0], N), "");
        assert_eq!(made.len(), 1);
        close(at(&doc, made[0], 123.0), [0.0, 123.0]);
    }

    #[test]
    fn the_start_chainage_is_the_alignment_s_start_station() {
        let (doc, made) = imported(1250.0, &line([0.0, 0.0], [0.0, 300.0], N), "");
        let a = arch(&doc, made[0]);
        assert_eq!(a.alignment_start_station(), Some(1250.0));
        assert!(a.alignment_station_equations().is_empty());
        close(at(&doc, made[0], 1250.0), [0.0, 0.0]);
        close(at(&doc, made[0], 1350.0), [0.0, 100.0]);
    }

    #[test]
    fn a_station_equation_counts_from_the_start_chainage() {
        let (doc, made) = imported(1000.0, &line([0.0, 0.0], [0.0, 500.0], N), "<StaEquation staInternal=\"1300\" staBack=\"1300\" staAhead=\"2000\"/>");
        close(at(&doc, made[0], 1200.0), [0.0, 200.0]);
        close(at(&doc, made[0], 2050.0), [0.0, 350.0]);
    }

    #[test]
    fn an_alignment_that_starts_on_a_curve_keeps_its_chainages() {
        let quarter = std::f64::consts::FRAC_PI_2 * 50.0;
        let off = 50.0 / 2f64.sqrt();
        for start in [0.0, 1250.0] {
            let g = curve("cw", [0.0, 0.0], [50.0, 0.0], [50.0, 50.0], N) + &line([50.0, 50.0], [150.0, 50.0], N);
            let (doc, made) = imported(start, &g, "");
            close(at(&doc, made[0], start + quarter / 2.0), [50.0 - off, off]);
            close(at(&doc, made[0], start + quarter + 60.0), [110.0, 50.0]);
        }
    }

    #[test]
    fn an_alignment_of_one_curve_to_the_left_is_imported() {
        let quarter = std::f64::consts::FRAC_PI_2 * 50.0;
        let off = 50.0 / 2f64.sqrt();
        let (doc, made) = imported(0.0, &curve("ccw", [0.0, 0.0], [-50.0, 0.0], [-50.0, 50.0], N), "");
        close(at(&doc, made[0], quarter / 2.0), [off - 50.0, off]);
    }

    #[test]
    fn a_short_gentle_first_arc_far_from_the_origin_is_imported() {
        let north = 6900000.0;
        let turn = 2.0 * 0.01f64.asin();
        let end = [30.0 * (1.0 - turn.cos()), 30.0 * turn.sin()];
        let g = curve("cw", [0.0, 0.0], [30.0, 0.0], end, north) + &line(end, [end[0], end[1] + 20.0], north);
        let (doc, made) = imported(0.0, &g, "");
        close(at_north(&doc, made[0], 30.0 * turn + 10.0, north), [end[0], end[1] + 10.0]);
    }

    #[test]
    fn arcs_right_and_left_pass_through_their_midpoints() {
        let mid = 50.0 + std::f64::consts::FRAC_PI_4 * 50.0;
        let off = 50.0 / 2f64.sqrt();
        for (rot, side) in [("cw", 1.0), ("ccw", -1.0)] {
            let g = line([0.0, 0.0], [0.0, 50.0], N) + &curve(rot, [0.0, 50.0], [50.0 * side, 50.0], [50.0 * side, 100.0], N) + &line([50.0 * side, 100.0], [100.0 * side, 100.0], N);
            let (doc, made) = imported(0.0, &g, "");
            close(at(&doc, made[0], mid), [(50.0 - off) * side, 50.0 + off]);
        }
    }

    #[test]
    fn a_spiral_curve_spiral_is_as_long_as_its_parts() {
        let (ts, sc) = ([0.0, 169.5101757573538], [1.9985718817937719, 229.450203528847]);
        let (cs, st) = ([270.549796471153, 498.0014281182062], [330.4898242426462, 500.0]);
        let spiral = |a, b| format!("<Spiral length=\"60\" spiType=\"clothoid\"><Start>{}</Start><End>{}</End></Spiral>", ne(a, N), ne(b, N));
        let g = line([0.0, 0.0], ts, N) + &spiral(ts, sc) + &curve("cw", sc, [300.499857, 199.500185], cs, N) + &spiral(cs, st) + &line(st, [500.0, 500.0], N);
        let (doc, made) = imported(0.0, &g, "");
        let pieces = arch(&doc, made[0]).alignment_pieces_with_curvature();
        assert_eq!(pieces.len(), 5);
        assert!(pieces.iter().any(|p| (p.1.abs() - 1.0 / 300.0).abs() < 1e-6));
    }

    #[test]
    fn a_short_gentle_arc_far_from_the_origin_is_imported() {
        let north = 6900000.0;
        let turn = 2.0 * 0.01f64.asin();
        let end = [30.0 * (1.0 - turn.cos()), 20.0 + 30.0 * turn.sin()];
        // The straight after it is not tangent, so the arc is kept by its points.
        let g = line([0.0, 0.0], [0.0, 20.0], north) + &curve("cw", [0.0, 20.0], [30.0, 20.0], end, north) + &line(end, [end[0], end[1] + 20.0], north);
        let (doc, made) = imported(0.0, &g, "");
        close(at_north(&doc, made[0], 30.0 + 30.0 * turn, north), [end[0], end[1] + 10.0]);
    }

    #[test]
    fn the_profile_stands_at_the_alignment_s_chainages() {
        let (doc, made) = imported(1000.0, &line([0.0, 0.0], [0.0, 500.0], N), "<Profile><ProfAlign name=\"FSL\"><PVI>1000 10</PVI><ParaCurve length=\"80\">1200 12</ParaCurve><PVI>1450 9.5</PVI></ProfAlign></Profile>");
        let pvis: Vec<(f64, f64, f64)> = arch(&doc, made[1]).profile_pvis().iter().map(|p| (p.point.x, p.point.y, p.curve_length)).collect();
        assert_eq!(pvis, [(1000.0, 10.0, 0.0), (1200.0, 12.0, 80.0), (1450.0, 9.5, 0.0)]);
    }

    #[test]
    fn a_road_has_its_chainages_and_levels() {
        let g = line([0.0, 0.0], [0.0, 300.0], N)
            + &curve("cw", [0.0, 300.0], [100.0, 300.0], [100.0, 400.0], N)
            + &line([100.0, 400.0], [350.0, 400.0], N)
            + &curve("ccw", [350.0, 400.0], [350.0, 550.0], [500.0, 550.0], N)
            + &line([500.0, 550.0], [500.0, 900.0], N);
        let (doc, made) = imported(1000.0, &g, "<Profile><ProfAlign name=\"FSL\"><PVI>1000 10</PVI><ParaCurve length=\"120\">1400 14</ParaCurve><PVI>1900 11</PVI></ProfAlign></Profile>");
        assert_eq!(made.len(), 2);
        let h = made[0];
        close(at(&doc, h, 1100.0), [0.0, 100.0]);
        close(at(&doc, h, 1378.5398), [29.2893, 370.7107]);
        close(at(&doc, h, 1824.889), [456.0658, 443.9337]);
        close(at(&doc, h, 2200.0), [500.0, 807.3009]);
        let pvis: Vec<(f64, f64, f64)> = arch(&doc, made[1]).profile_pvis().iter().map(|p| (p.point.x, p.point.y, p.curve_length)).collect();
        for (chainage, level) in [(1000.0, 10.0), (1200.0, 12.0), (1340.0, 13.4), (1400.0, 13.76), (1460.0, 13.64), (1700.0, 12.2), (1900.0, 11.0)] {
            let got = crate::modules::civil::point_alignment::profile_elevation(&pvis, chainage).unwrap();
            assert!((got - level).abs() < 1e-6, "{chainage}: {got} is not {level}");
        }
    }
}
