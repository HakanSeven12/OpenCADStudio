//! Civil objects made in an empty drawing, against the shapes and sizes they
//! were given: what they draw, their bodies and their Properties rows.

use super::*;
use crate::entities::object::{PropSection, PropValue};
use document::types::{Color, Vector3};
use document::{CadDocument, Document};

fn v2(x: f64, y: f64) -> Vector2 {
    Vector2::new(x, y)
}

fn v3(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(x, y, z)
}

/// An empty drawing whose unit is `units` (INSUNITS).
fn drawing(units: i16) -> Document {
    use_surface_engine();
    let mut doc = CadDocument::new();
    doc.header.insertion_units = units;
    doc.into()
}

const INCHES: i16 = 1;
const METRES: i16 = 6;

fn data(doc: &Document, handle: Handle) -> &ToolsetEntity {
    civil_data(doc.get_entity(handle).expect("the object is in the drawing")).expect("a civil object")
}

/// The lines `handle` draws in plan.
fn lines(doc: &Document, handle: Handle) -> Vec<Vec<[f64; 3]>> {
    let drawn = decoded(data(doc, handle), handle.value(), doc).expect("the object draws");
    drawn.polylines.iter().flat_map(|p| runs(&p.points)).collect()
}

/// NaN separated points as their runs.
fn runs(points: &[[f64; 3]]) -> Vec<Vec<[f64; 3]>> {
    points.split(|p| p[0].is_nan()).filter(|r| !r.is_empty()).map(<[_]>::to_vec).collect()
}

fn length(run: &[[f64; 3]]) -> f64 {
    run.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6)
}

/// Whether one of `lines` runs from `a` to `b`, either way.
fn joins(lines: &[Vec<[f64; 3]>], a: [f64; 3], b: [f64; 3]) -> bool {
    lines.iter().any(|l| (near(l[0], a) && near(l[l.len() - 1], b)) || (near(l[0], b) && near(l[l.len() - 1], a)))
}

/// The value the row `field` shows.
fn shown(sections: &[PropSection], field: &str) -> String {
    let row = sections.iter().flat_map(|s| &s.props).find(|p| p.field == field).unwrap_or_else(|| panic!("no row {field}"));
    match &row.value {
        PropValue::Choice { selected, .. } => selected.clone(),
        PropValue::PlainText(v) | PropValue::ReadOnly(v) | PropValue::EditText(v) => v.clone(),
        _ => panic!("the row {field} shows no text"),
    }
}

fn rows(doc: &Document, handle: Handle) -> Vec<PropSection> {
    properties(doc.get_entity(handle).unwrap(), doc)
}

/// The number a row starts with.
fn number(sections: &[PropSection], field: &str) -> f64 {
    let text = shown(sections, field);
    let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(text.len());
    text[..end].parse().unwrap_or_else(|_| panic!("{field} shows {text}"))
}

/// The surface `z(x, y)` over the squares `cells` of side `side`, each two
/// triangles.
fn surface(doc: &mut Document, name: &str, side: f64, cells: &[(i32, i32)], z: impl Fn(f64, f64) -> f64) -> Handle {
    let mut vertices: Vec<Vector3> = Vec::new();
    let mut triangles = Vec::new();
    for &(i, j) in cells {
        let corner = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(a, b)| {
            let (x, y) = (f64::from(i + a) * side, f64::from(j + b) * side);
            vertices.iter().position(|v| v.x == x && v.y == y).unwrap_or_else(|| {
                vertices.push(v3(x, y, z(x, y)));
                vertices.len() - 1
            })
        });
        triangles.push([corner[0], corner[1], corner[2]]);
        triangles.push([corner[0], corner[2], corner[3]]);
    }
    let hidden = vec![false; triangles.len()];
    c3d::add_tin_surface_from_triangles(doc, name, &vertices, &triangles, &hidden, None).unwrap()
}

#[test]
fn an_alignment_draws_its_tangents_and_its_curve() {
    let mut doc = drawing(METRES);
    let corner = [v2(0.0, 0.0), v2(100.0, 0.0), v2(100.0, 100.0)];
    let handle = c3d::add_alignment_with_curves(&mut doc, "Main Street", &corner, &[c3d::VertexCurve::Arc(20.0)], None).unwrap();
    let drawn = lines(&doc, handle);
    assert_eq!(drawn.len(), 3);
    assert!(joins(&drawn, [0.0, 0.0, 0.0], [80.0, 0.0, 0.0]));
    assert!(joins(&drawn, [100.0, 20.0, 0.0], [100.0, 100.0, 0.0]));
    let arc = drawn.iter().find(|l| l.len() > 2).expect("the curve");
    assert!(arc.iter().all(|p| ((p[0] - 80.0).hypot(p[1] - 20.0) - 20.0).abs() < 1e-6));
    // For picking the pieces are one buffer with a gap after each.
    let picked = render(data(&doc, handle), handle.value(), &doc).expect("the alignment can be picked");
    let RenderObject::Lines(points) = picked.object else { panic!("lines are picked") };
    assert_eq!(runs(&points), drawn);

    let panel = rows(&doc, handle);
    assert_eq!(shown(&panel, "ext_civil_name"), "Main Street");
    let styles: Vec<String> = style_choices(&doc, c3d::CivilStyleKind::Alignment).into_iter().map(|s| s.0).collect();
    assert!(styles.contains(&shown(&panel, ALIGNMENT_STYLE)));
}

#[test]
fn masked_stations_leave_gaps_cut_at_their_ends() {
    // Stations 100 to 120 round a corner at 110.
    let path = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0)];
    let left = unmasked(&path, 100.0, &[(104.0, 106.0), (110.0, 115.0)]);
    assert_eq!(left, [vec![v2(0.0, 0.0), v2(4.0, 0.0)], vec![v2(6.0, 0.0), v2(10.0, 0.0)], vec![v2(10.0, 5.0), v2(10.0, 10.0)]]);
    assert_eq!(unmasked(&path, 100.0, &[]), [path.to_vec()]);
    assert!(unmasked(&path, 100.0, &[(90.0, 130.0)]).is_empty());
}

#[test]
fn the_ground_is_read_along_an_alignment_and_beside_it() {
    let mut doc = drawing(METRES);
    let all: Vec<(i32, i32)> = (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).collect();
    let plane = |x: f64, y: f64| 10.0 + 0.1 * x + 0.2 * y;
    let ground = surface(&mut doc, "Ground", 20.0, &all, plane);
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(-20.0, 50.0), v2(120.0, 50.0)], None).unwrap();
    let read = |offset: f64| ground_runs(&doc, road.value(), ground.value(), offset).expect("the ground reads");
    // The surface starts 20 along the road and is 100 across.
    for (offset, y) in [(0.0, 50.0), (10.0, 40.0), (-10.0, 60.0)] {
        let found = read(offset);
        assert_eq!(found.len(), 1);
        let (first, last) = (found[0][0], found[0][found[0].len() - 1]);
        assert!((first.x - 20.0).abs() < 1e-6 && (last.x - 120.0).abs() < 1e-6);
        assert!(found[0].iter().all(|p| (p.y - plane(p.x - 20.0, y)).abs() < 1e-6), "offset {offset}");
    }
    assert!(read(200.0).is_empty());
    assert!(ground_runs(&doc, ground.value(), road.value(), 0.0).is_none());

    // A column of cells missing at x = 40 to 60 breaks the ground there.
    let holed: Vec<(i32, i32)> = all.iter().copied().filter(|c| c.0 != 2).collect();
    let holed = surface(&mut doc, "Holed", 20.0, &holed, plane);
    let found = ground_runs(&doc, road.value(), holed.value(), 0.0).unwrap();
    let ends: Vec<(f64, f64)> = found.iter().map(|r| (r[0].x.round(), r[r.len() - 1].x.round())).collect();
    assert_eq!(ends, [(20.0, 60.0), (80.0, 120.0)]);
}

#[test]
fn a_profile_that_follows_its_surface_shows_the_ground() {
    let mut doc = drawing(METRES);
    let ground = surface(&mut doc, "Ground", 100.0, &[(0, 0)], |x, _| 50.0 + x / 4.0);
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 50.0), v2(100.0, 50.0)], None).unwrap();
    let sampled = c3d::add_surface_profile(&mut doc, road, ground, "EG", 0.0, None, None).unwrap();
    follow_surface(&mut doc, sampled);
    let shown_runs = profile_runs(&doc, sampled.value());
    assert_eq!(shown_runs.len(), 1);
    assert!(shown_runs[0].iter().all(|p| (p.y - (50.0 + p.x / 4.0)).abs() < 1e-6));
    assert!(holds_its_ground(&doc, sampled.value()));

    // A designed profile shows its own line.
    let design = c3d::add_profile(&mut doc, road, "FG", &[v2(0.0, 60.0), v2(100.0, 65.0)], &[], None).unwrap();
    let line = profile_runs(&doc, design.value());
    assert_eq!((line[0][0], line[0][line[0].len() - 1]), (v2(0.0, 60.0), v2(100.0, 65.0)));
    assert!(holds_its_ground(&doc, design.value()));
    assert_eq!(shown(&rows(&doc, design), "ext_civil_name"), "FG");
}

#[test]
fn a_profile_view_draws_its_profile_on_its_own_scale() {
    let mut doc = drawing(METRES);
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 0.0), v2(400.0, 0.0)], None).unwrap();
    let grade_breaks = [v2(0.0, 100.0), v2(100.0, 110.0), v2(300.0, 120.0), v2(400.0, 140.0)];
    c3d::add_profile(&mut doc, road, "FG", &grade_breaks, &[0.0, 0.0], None).unwrap();
    let whole = c3d::add_profile_view(&mut doc, road, "Whole", v2(1000.0, 500.0), None).unwrap();
    let frame = data(&doc, whole).profile_view_frame().unwrap();
    let at = |frame: &ProfileViewFrame, station: f64, elevation: f64| {
        let p = frame.to_drawing(station, elevation);
        [p.x, p.y, 0.0]
    };
    let drawn = lines(&doc, whole);
    for tangent in grade_breaks.windows(2) {
        assert!(joins(&drawn, at(&frame, tangent[0].x, tangent[0].y), at(&frame, tangent[1].x, tangent[1].y)));
    }

    // A view of stations 100 to 300 has the tangent between them, at its own place.
    let part = c3d::add_profile_view_with_range(&mut doc, road, "Part", v2(1000.0, 0.0), Some((100.0, 300.0)), Some((90.0, 150.0)), None).unwrap();
    let frame = data(&doc, part).profile_view_frame().unwrap();
    assert!(joins(&lines(&doc, part), at(&frame, 100.0, 110.0), at(&frame, 300.0, 120.0)));
}

#[test]
fn a_feature_line_draws_at_its_elevations() {
    let mut doc = drawing(METRES);
    let site = c3d::add_site(&mut doc, "Site 1", "").unwrap();
    let points = [v3(3.0, 4.0, 10.0), v3(23.0, 4.0, 12.0), v3(23.0, 34.0, 9.0)];
    let line = c3d::add_feature_line(&mut doc, site, "Kerb", &points, None).unwrap();
    let other = c3d::add_feature_line(&mut doc, site, "Ditch", &[v3(50.0, 50.0, 1.0), v3(60.0, 50.0, 2.0)], None).unwrap();
    assert_eq!(lines(&doc, line), [points.map(|p| [p.x, p.y, p.z]).to_vec()]);
    assert_eq!(lines(&doc, other), [vec![[50.0, 50.0, 1.0], [60.0, 50.0, 2.0]]]);
    let vertices = feature_line_points(data(&doc, line), line.value(), &doc).unwrap();
    assert_eq!(vertices, points.map(|p| ([p.x, p.y, p.z], 0.0)));
    assert!(feature_line_record(data(&doc, line), &doc).is_some());
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 0.0), v2(9.0, 0.0)], None).unwrap();
    assert!(feature_line_points(data(&doc, road), road.value(), &doc).is_none());
}

#[test]
fn a_parcel_shows_its_area_perimeter_and_site() {
    let mut doc = drawing(METRES);
    let site = c3d::add_site(&mut doc, "North", "").unwrap();
    let parcel = c3d::add_parcel(&mut doc, site, &[v2(5.0, 5.0), v2(105.0, 5.0), v2(105.0, 45.0), v2(5.0, 45.0)], None).unwrap();
    assert!(is_parcel(doc.get_entity(parcel).unwrap()));
    let panel = rows(&doc, parcel);
    assert_eq!(number(&panel, "ext_civil_parcel_area"), 4000.0);
    assert_eq!(number(&panel, "ext_civil_parcel_perimeter"), 280.0);
    assert!(shown(&panel, "ext_civil_parcel_area").ends_with("sq.m"));
    assert_eq!(shown(&panel, "ext_civil_parcel_site"), "North");
    let outline = lines(&doc, parcel);
    assert_eq!(outline.len(), 1);
    assert!((length(&outline[0]) - 280.0).abs() < 1e-6 && near(outline[0][0], outline[0][outline[0].len() - 1]));
    // The lot line round it draws the same loop.
    let lot = doc.entities().find(|e| civil_class(e) == Some("AECC_PARCEL_SEGMENT")).map(|e| e.common().handle).expect("the lot line");
    assert!((lines(&doc, lot).iter().map(|l| length(l)).sum::<f64>() - 280.0).abs() < 1e-6);
    assert!(!is_parcel(doc.get_entity(lot).unwrap()));
}

#[test]
fn a_parcel_s_area_counts_its_arcs_and_leaves_out_its_holes() {
    let mut doc = drawing(METRES);
    let site = c3d::add_site(&mut doc, "South", "").unwrap();
    // A square of 10 with a half circle of radius 5 outside its south side.
    let loop_ = [(v2(0.0, 0.0), 1.0), (v2(10.0, 0.0), 0.0), (v2(10.0, 10.0), 0.0), (v2(0.0, 10.0), 0.0)];
    let (_, made) = c3d::add_lot_line(&mut doc, site, &loop_, true, None).unwrap();
    let panel = rows(&doc, made[0]);
    let half = std::f64::consts::PI * 5.0;
    assert!((number(&panel, "ext_civil_parcel_area") - (100.0 + half * 5.0 / 2.0)).abs() < 0.01);
    assert!((number(&panel, "ext_civil_parcel_perimeter") - (30.0 + half)).abs() < 0.05);

    let outer = c3d::add_parcel(&mut doc, site, &[v2(100.0, 0.0), v2(200.0, 0.0), v2(200.0, 100.0), v2(100.0, 100.0)], None).unwrap();
    let inner = c3d::add_parcel(&mut doc, site, &[v2(140.0, 40.0), v2(160.0, 40.0), v2(160.0, 60.0), v2(140.0, 60.0)], None).unwrap();
    assert_eq!(number(&rows(&doc, inner), "ext_civil_parcel_area"), 400.0);
    assert_eq!(number(&rows(&doc, outer), "ext_civil_parcel_area"), 9600.0);
}

#[test]
fn two_drawings_with_sites_of_one_size_keep_their_own_parcels() {
    let parcel_at = |x: f64| {
        let mut doc = drawing(METRES);
        let site = c3d::add_site(&mut doc, "Site", "").unwrap();
        let parcel = c3d::add_parcel(&mut doc, site, &[v2(x, 5.5), v2(x + 10.0, 5.5), v2(x + 10.0, 15.5), v2(x, 15.5)], None).unwrap();
        (doc, parcel)
    };
    let (first, a) = parcel_at(100.5);
    let (second, b) = parcel_at(300.5);
    let west = |doc: &Document, h: Handle| lines(doc, h)[0].iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    assert_eq!((west(&first, a), west(&second, b)), (100.5, 300.5));
}

/// An 18 inch concrete pipe has walls 2.5 inches thick.
const PIPE: &str = "18 inch Concrete Pipe";

#[test]
fn a_pipe_draws_its_walls_and_shows_its_size() {
    let mut doc = drawing(INCHES);
    let network = c3d::add_pipe_network(&mut doc, "Storm", None).unwrap();
    let pipe = c3d::add_pipe_of_size(&mut doc, network, PIPE, v3(0.0, 0.0, -40.0), v3(1000.0, 0.0, -50.0)).unwrap();
    let drawn = lines(&doc, pipe);
    // The outside walls, and an end line across each end.
    for side in [11.5, -11.5] {
        assert!(joins(&drawn, [0.0, side, 0.0], [1000.0, side, 0.0]), "{drawn:?}");
    }
    for end in [0.0, 1000.0] {
        assert!(joins(&drawn, [end, 11.5, 0.0], [end, -11.5, 0.0]), "{drawn:?}");
    }
    let panel = rows(&doc, pipe);
    assert_eq!(shown(&panel, "ext_civil_pipe_length"), "1000.000");
    assert_eq!(shown(&panel, PIPE_SLOPE), "1.00%");
    assert_eq!(shown(&panel, PIPE_PART_SIZE), PIPE);
    let sizes = panel.iter().flat_map(|s| &s.props).find_map(|p| match &p.value {
        PropValue::Choice { options, .. } if p.field == PIPE_PART_SIZE => Some(options),
        _ => None,
    });
    let place = |size: &str| sizes.unwrap().iter().position(|s| s == size).unwrap();
    assert!(place("12 inch Concrete Pipe") < place(PIPE) && place(PIPE) < place("108 inch Concrete Pipe"));
    assert_eq!(pipe_cut_data(data(&doc, pipe), &doc), Some(([0.0, 0.0, -40.0], [1000.0, 0.0, -50.0], Some(18.0), Some(23.0))));

    // Its body is a tube of those two sizes round its centre line.
    assert!(has_model(data(&doc, pipe)));
    let made = bodies(data(&doc, pipe), pipe.value(), &doc);
    assert_eq!(made.len(), 1);
    let (a, b) = (glam::DVec3::new(0.0, 0.0, -40.0), glam::DVec3::new(1000.0, 0.0, -50.0));
    let axis = (b - a).normalize();
    // Round in 24 flat sides, which pass a little nearer to the centre line than their corners.
    let flat = (std::f64::consts::PI / 24.0).cos();
    let mut farthest = [0.0f64; 2];
    for p in made[0].1.triangles.iter().flatten() {
        let r = (*p - a).cross(axis).length();
        let (k, wall) = if r < 10.0 { (0, 9.0) } else { (1, 11.5) };
        assert!(r > wall * flat - 1e-6 && r < wall + 1e-6, "{r}");
        farthest[k] = farthest[k].max(r);
    }
    assert!((farthest[0] - 9.0).abs() < 1e-6 && (farthest[1] - 11.5).abs() < 1e-6, "{farthest:?}");
    assert_eq!(part_points(data(&doc, pipe), pipe.value(), &doc), [a, b]);
    // Seen from the side the body stands for the pipe, without other lines.
    assert!(model(data(&doc, pipe), pipe.value(), &doc).is_some_and(|m| m.polylines.is_empty()));
}

#[test]
fn a_structure_is_as_wide_as_its_walls_and_cuts_the_pipe_that_enters_it() {
    let mut doc = drawing(INCHES);
    let network = c3d::add_pipe_network(&mut doc, "Storm", None).unwrap();
    // 48 inside with walls of 5, 72 from rim to sump on a floor of 6.
    let size = [("SID", 48.0), ("SCH", 24.0), ("WTh", 5.0), ("FTh", 6.0), ("SFD", 24.0), ("SFH", 4.0), ("SRS", 72.0)];
    let family = "Concentric Cylindrical Structure";
    let manhole = c3d::add_structure_of_size(&mut doc, network, family, &size, v3(0.0, 0.0, 100.0), 0.0).unwrap();
    let outline = lines(&doc, manhole);
    assert!(outline.iter().flatten().all(|p| (p[0].hypot(p[1]) - 29.0).abs() < 1e-6));

    let made = bodies(data(&doc, manhole), manhole.value(), &doc);
    let heights: Vec<f64> = made[0].1.triangles.iter().flatten().map(|p| p.z).collect();
    let (low, high) = heights.iter().fold((f64::MAX, f64::MIN), |(l, h), z| (l.min(*z), h.max(*z)));
    assert!((high - 100.0).abs() < 1e-6 && (low - 22.0).abs() < 1e-6, "{low} to {high}");
    assert_eq!(part_points(data(&doc, manhole), manhole.value(), &doc), [glam::DVec3::new(0.0, 0.0, 100.0)]);

    let (found, values) = structure_part_size(data(&doc, manhole), &doc).unwrap();
    assert_eq!(found, family);
    for (code, value) in size {
        assert!(values.iter().any(|v| v.0 == code && (v.1 - value).abs() < 1e-9), "{code}");
    }
    let panel = rows(&doc, manhole);
    assert_eq!(shown(&panel, STRUCTURE_ELEVATION), "100.000");
    assert_eq!(shown(&panel, "ext_civil_structure_size_sid"), "48");

    let pipe = c3d::add_pipe_of_size(&mut doc, network, PIPE, v3(0.0, 0.0, 40.0), v3(1000.0, 0.0, 30.0)).unwrap();
    c3d::connect_pipe(&mut doc, pipe, Some(manhole), None).unwrap();
    let drawn = lines(&doc, pipe);
    let nearest = drawn.iter().flatten().map(|p| p[0].hypot(p[1])).fold(f64::MAX, f64::min);
    assert!((nearest - 29.0).abs() < 1e-6, "{nearest}");
    // The end inside the manhole has no end line, the free one keeps its own.
    assert!(joins(&drawn, [1000.0, 11.5, 0.0], [1000.0, -11.5, 0.0]));
    assert!(!joins(&drawn, [0.0, 11.5, 0.0], [0.0, -11.5, 0.0]));
}

#[test]
fn pressure_parts_draw_their_centre_lines_and_legs() {
    let mut doc = drawing(INCHES);
    let network = c3d::add_pressure_network(&mut doc, "Water", None).unwrap();
    let straight = c3d::add_pressure_pipe(&mut doc, network, v3(0.0, 0.0, 5.0), v3(100.0, 0.0, 15.0)).unwrap();
    assert_eq!(lines(&doc, straight), [vec![[0.0, 0.0, 5.0], [100.0, 0.0, 15.0]]]);
    // A quarter circle of radius 100 about (0, 100), rising evenly.
    let bulge = std::f64::consts::FRAC_PI_8.tan();
    let bent = c3d::add_pressure_arc_pipe(&mut doc, network, v3(0.0, 0.0, 0.0), v3(100.0, 100.0, 10.0), bulge).unwrap();
    let arc = lines(&doc, bent).remove(0);
    assert!(arc.len() > 8);
    for p in &arc {
        assert!((p[0].hypot(p[1] - 100.0) - 100.0).abs() < 1e-6, "{p:?}");
        let turned = p[0].atan2(100.0 - p[1]) / std::f64::consts::FRAC_PI_2;
        assert!((p[2] - 10.0 * turned).abs() < 1e-6, "{p:?}");
    }
    let tee = c3d::add_pressure_tee(&mut doc, network, v3(500.0, 0.0, 0.0), 0.0).unwrap();
    let ports: Vec<[f64; 3]> = data(&doc, tee).pressure_ports().unwrap().iter().map(|p| [p.position.x, p.position.y, p.position.z]).collect();
    assert_eq!(ports.len(), 3);
    let legs = lines(&doc, tee);
    assert_eq!(legs.iter().map(|l| l[l.len() - 1]).collect::<Vec<_>>(), ports);
    assert!(legs.iter().all(|l| near(l[0], legs[0][0])), "the legs meet");
    for part in [straight, bent, tee] {
        assert!(!bodies(data(&doc, part), part.value(), &doc)[0].1.triangles.is_empty());
    }
    assert_eq!(part_points(data(&doc, tee), tee.value(), &doc).len(), 3);
}

#[test]
fn a_cogo_point_shows_its_number_position_and_description() {
    let mut doc = drawing(METRES);
    let point = c3d::add_cogo_point(&mut doc, Some(12), v3(100.25, 200.5, 7.125), Some("TREE"), None, None).unwrap();
    let entity = doc.get_entity(point).unwrap();
    assert_eq!(cogo_point_position(entity, &doc), Some(glam::DVec3::new(100.25, 200.5, 7.125)));
    assert_eq!(cogo_point_row(entity, &doc), Some((12, glam::DVec3::new(100.25, 200.5, 7.125), "TREE".to_string())));
    let panel = rows(&doc, point);
    for (field, value) in [("ext_civil_point_number", "12"), ("ext_civil_description", "TREE"), ("ext_civil_easting", "100.2500"), ("ext_civil_northing", "200.5000"), ("ext_civil_elevation", "7.1250")] {
        assert_eq!(shown(&panel, field), value);
    }
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 0.0), v2(9.0, 0.0)], None).unwrap();
    assert!(cogo_point_row(doc.get_entity(road).unwrap(), &doc).is_none());
}

#[test]
fn a_sample_line_shows_its_name_and_station() {
    let mut doc = drawing(METRES);
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 0.0), v2(100.0, 0.0), v2(100.0, 100.0)], None).unwrap();
    let group = c3d::add_sample_line_group(&mut doc, road, "Group", None).unwrap();
    c3d::add_sample_line(&mut doc, group, "A", 20.0, 10.0, 15.0, None).unwrap();
    let second = c3d::add_sample_line(&mut doc, group, "B", 150.0, 10.0, 15.0, None).unwrap();
    let panel = rows(&doc, second);
    assert_eq!(shown(&panel, "ext_civil_name"), "B");
    assert_eq!(shown(&panel, "ext_civil_station"), "150.000");
}

#[test]
fn a_catchment_draws_its_closed_boundary() {
    let mut doc = drawing(METRES);
    let (catchment, _) = c3d::add_catchment(&mut doc, "Basin", "Basins", None, None, None).unwrap();
    // The record the codec writes holds a square of 100.
    let outline = lines(&doc, catchment).remove(0);
    assert!((length(&outline) - 400.0).abs() < 1e-6 && near(outline[0], outline[outline.len() - 1]));
    assert_eq!(shown(&rows(&doc, catchment), "ext_civil_name"), "Basin");
}

#[test]
fn an_assembly_draws_its_baseline_through_its_origin() {
    let mut doc = drawing(METRES);
    let assembly = c3d::add_assembly(&mut doc, "Lane", v3(30.0, 40.0, 0.0), None).unwrap();
    let upright = lines(&doc, assembly).into_iter().find(|l| l.len() == 2 && l[0][0] == 30.0 && l[1][0] == 30.0).expect("the baseline");
    assert!(((upright[0][1] + upright[1][1]) / 2.0 - 40.0).abs() < 1e-9);
}

#[test]
fn a_volume_surface_reports_cut_and_fill_with_their_factors() {
    let mut doc = drawing(METRES);
    let base = surface(&mut doc, "Existing", 10.0, &[(0, 0), (1, 0)], |_, _| 5.0);
    // 2 above the base at the west end, 2 below it at the east end.
    let other = surface(&mut doc, "Design", 10.0, &[(0, 0), (1, 0)], |x, _| 7.0 - x / 5.0);
    let props = c3d::SurfaceProperties { name: "Volume".into(), description: "Lot 4".into(), ..Default::default() };
    let volume = c3d::add_tin_volume_surface(&mut doc, &props, base, other, (1.0, 1.5)).unwrap();
    let panel = rows(&doc, volume);
    assert_eq!(shown(&panel, "ext_civil_name"), "Volume");
    assert_eq!(shown(&panel, "ext_civil_description"), "Lot 4");
    assert_eq!(shown(&panel, "ext_civil_base_surface"), "Existing");
    assert_eq!(shown(&panel, "ext_civil_comparison_surface"), "Design");
    // Two wedges 10 long, 10 wide and 2 high: 100 each, the fill by 1.5.
    assert_eq!(shown(&panel, "ext_civil_cut_volume"), "100.000");
    assert_eq!(shown(&panel, "ext_civil_fill_volume"), "150.000");
    assert_eq!(shown(&panel, "ext_civil_net_volume"), "50.000");
    assert_eq!(shown(&panel, "ext_civil_total_area"), "200.000");
}

#[test]
fn contours_and_elevation_bands_lie_where_the_plane_reaches_them() {
    let mut doc = drawing(METRES);
    let handle = surface(&mut doc, "Slope", 100.0, &[(0, 0)], |x, _| x / 10.0 + 0.5);
    let style = c3d::surface_style(&doc, handle).expect("the surface has a style");
    c3d::set_surface_contour_intervals(&mut doc, style, 1.0, 5.0, "test", 0.0).unwrap();
    let all = [(SURFACE_MAJOR_CONTOUR, true), (SURFACE_MINOR_CONTOUR, true), (SURFACE_ELEVATIONS, true), (SURFACE_TRIANGLES, false), (SURFACE_BOUNDARY, false)];
    c3d::set_surface_style_shown(&mut doc, style, &all, "test", 0.0).unwrap();
    assert_eq!(surface_intervals(&doc, handle), Some((1.0, 5.0)));
    assert!(surface_style_shows(&doc, style, SURFACE_ELEVATIONS) && !surface_style_shows(&doc, style, SURFACE_TRIANGLES));
    // From 0.5 to 10.5: a line of 100 at every whole elevation 1 to 10.
    let contours = surface_contours(data(&doc, handle), handle, &doc);
    let mut heights: Vec<f64> = contours.iter().map(|c| c[0][2].round()).collect();
    heights.sort_by(f64::total_cmp);
    assert_eq!(heights, (1..=10).map(f64::from).collect::<Vec<_>>());
    for run in &contours {
        assert!((length(run) - 100.0).abs() < 1e-6);
        assert!(run.iter().all(|p| (p[0] - (run[0][2] - 0.5) * 10.0).abs() < 1e-6));
    }
    assert_eq!(lines(&doc, handle).len(), 10, "only the contours are shown");

    let bands = [(Color::Index(1), 0.0, 3.0), (Color::Index(3), 3.0, 20.0)];
    set_elevation_ranges(&mut doc, handle, &bands).unwrap();
    assert_eq!(elevation_ranges(&doc, handle), bands);
    let drawn = decoded(data(&doc, handle), handle.value(), &doc).unwrap();
    let area = |tris: &[[f64; 3]]| tris.chunks(3).map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0).sum::<f64>();
    let areas: Vec<f64> = drawn.fills.iter().map(|f| area(&f.tris).round()).collect();
    // The plane reaches 3 at x = 25.
    assert_eq!(areas, [2500.0, 7500.0]);
    set_elevation_ranges(&mut doc, handle, &[]).unwrap();
    assert!(elevation_ranges(&doc, handle).is_empty());
    let road = c3d::add_alignment(&mut doc, "Road", &[v2(0.0, 0.0), v2(9.0, 0.0)], None).unwrap();
    assert!(set_elevation_ranges(&mut doc, road, &bands).is_err());
}

#[test]
fn less_detail_doubles_the_interval_up_to_four_times() {
    assert_eq!(less_detail_interval(0.5, 0.0), 0.5);
    assert_eq!(less_detail_interval(0.5, 1.0), 1.0);
    assert_eq!(less_detail_interval(1.0, 3.0), 2.0);
    assert_eq!(less_detail_interval(1.0, 100.0), 4.0);
}

#[test]
fn a_direction_reads_as_a_quadrant_bearing() {
    let direction = |degrees: f64| bearing(degrees.to_radians(), &[]);
    assert_eq!(direction(90.0), "N0° 00' 00\"E");
    assert_eq!(direction(60.0), "N30° 00' 00\"E");
    assert_eq!(direction(135.0), "N45° 00' 00\"W");
    assert_eq!(direction(200.5), "S69° 30' 00\"W");
    assert_eq!(direction(-45.0), "S45° 00' 00\"E");
    // 2385 is the option of whole degrees, each one more a digit more.
    let angle = 12.0 + 34.0 / 60.0 + 56.78 / 3600.0;
    assert_eq!(dms(angle, &[2385]), "13°");
    assert_eq!(dms(angle, &[2391]), "12° 34' 56.78\"");
}
