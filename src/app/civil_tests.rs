//! The civil commands carried out: `CREATEALIGNMENT` turns a bulged polyline
//! into an alignment of fixed lines and fixed arcs.

use crate::app::OpenCADStudio;
use crate::modules::surface::command::SurfaceRequest;
use document::entities::{LwPolyline, LwVertex};
use document::types::Vector2;
use document::{classes::civil as c3d, EntityType, Handle};

/// An alignment's decoded elements and solved pieces.
type Alignment = (Vec<c3d::AlignmentElement>, Vec<(c3d::AlignmentPiece, f64, Vec<Vector2>)>);

fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    (app, i)
}

/// An open polyline through `points`, the bulge of each segment on the
/// vertex it leaves.
fn polyline(app: &mut OpenCADStudio, points: &[([f64; 2], f64)], closed: bool) -> Handle {
    let i = app.active_tab;
    let mut pl = LwPolyline::new();
    pl.vertices = points
        .iter()
        .map(|(p, bulge)| {
            let mut vertex = LwVertex::new(Vector2::new(p[0], p[1]));
            vertex.bulge = *bulge;
            vertex
        })
        .collect();
    pl.is_closed = closed;
    app.tabs[i].scene.add_entity(EntityType::LwPolyline(pl))
}

fn create(app: &mut OpenCADStudio, handle: Handle, radius: f64) -> Result<String, String> {
    let i = app.active_tab;
    let mut values = std::collections::HashMap::new();
    values.insert("radius", radius);
    let req = SurfaceRequest { command: "CREATEALIGNMENT", objects: [vec![handle], Vec::new(), Vec::new()], values, ..Default::default() };
    app.civil(i, &req)
}

/// The elements and solved pieces (with curvature) of the drawing's
/// alignments, in the order they were created.
fn alignments(app: &OpenCADStudio) -> Vec<Alignment> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Arch(a) if a.dxf_name == "AECC_ALIGNMENT" => {
                    Some((a.alignment_elements()?, a.alignment_pieces_with_curvature()))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The total length of the solved pieces: lines as chords, curves as the
/// arc through their first, middle and last point.
fn pieces_length(pieces: &[(c3d::AlignmentPiece, f64, Vec<Vector2>)]) -> f64 {
    pieces
        .iter()
        .map(|(kind, _, points)| match kind {
            c3d::AlignmentPiece::Line => points.windows(2).map(|w| w[0].distance(&w[1])).sum::<f64>(),
            _ => {
                assert!(points.len() >= 3);
                arc_length(points[0], points[points.len() / 2], points[points.len() - 1])
            }
        })
        .sum()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-7
}

fn near2(a: Vector2, b: Vector2) -> bool {
    near(a.x, b.x) && near(a.y, b.y)
}

/// The elements of `elements` in station order: the links carry the path,
/// the records come in id order.
fn chain(elements: &[c3d::AlignmentElement]) -> Vec<&c3d::AlignmentElementKind> {
    let mut order = Vec::new();
    let mut at = elements.iter().find(|e| e.previous == 0).expect("a first element").id;
    loop {
        let e = elements.iter().find(|e| e.id == at).expect("a linked element");
        order.push(&e.kind);
        match e.next {
            0 => return order,
            next => at = next,
        }
    }
}

/// The length of the arc through three points in order.
fn arc_length(a: Vector2, m: Vector2, b: Vector2) -> f64 {
    // The circumcentre of the three points.
    let d = 2.0 * (a.x * (m.y - b.y) + m.x * (b.y - a.y) + b.x * (a.y - m.y));
    let sq = |p: Vector2| p.x * p.x + p.y * p.y;
    let center = Vector2::new(
        (sq(a) * (m.y - b.y) + sq(m) * (b.y - a.y) + sq(b) * (a.y - m.y)) / d,
        (sq(a) * (b.x - m.x) + sq(m) * (a.x - b.x) + sq(b) * (m.x - a.x)) / d,
    );
    let angle = |p: Vector2| (p.y - center.y).atan2(p.x - center.x);
    // The sweep walked through the points, each step the short way round.
    let mut sweep = 0.0;
    for w in [a, m, b].windows(2) {
        let mut step = angle(w[1]) - angle(w[0]);
        if step > std::f64::consts::PI {
            step -= std::f64::consts::TAU;
        } else if step < -std::f64::consts::PI {
            step += std::f64::consts::TAU;
        }
        sweep += step;
    }
    a.distance(&center) * sweep.abs()
}

/// A line, an arc bulging to (150, 50), and a line: the alignment keeps
/// every vertex, the arc runs through its bulge's middle point, and the
/// stationing closes over the pieces.
#[test]
fn a_bulged_polyline_becomes_lines_and_a_fixed_arc() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 1.0), ([100.0, 100.0], 0.0), ([200.0, 100.0], 0.0)], false);
    create(&mut app, handle, 0.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [(elements, pieces)] = runs.as_slice() else { panic!("one alignment") };

    // The design elements in station order (the records come in id order,
    // the links carry the path): a line to the arc, the fixed arc through
    // the bulge's three points, a line on.
    let order = chain(elements);
    assert!(matches!(
        order.as_slice(),
        [c3d::AlignmentElementKind::FixedLine { .. }, c3d::AlignmentElementKind::FixedArc { .. }, c3d::AlignmentElementKind::FixedLine { .. }]
    ));
    for e in elements {
        let c3d::AlignmentElementKind::FixedArc { start, mid, end } = &e.kind else { continue };
        assert!(near2(*start, Vector2::new(100.0, 0.0)));
        assert!(near2(*mid, Vector2::new(150.0, 50.0)));
        assert!(near2(*end, Vector2::new(100.0, 100.0)));
    }

    // The solved path is continuous and stations over the geometry:
    // 100 of line, a 50 radius half turn, 100 of line.
    assert!(pieces.windows(2).all(|w| near2(w[0].2[w[0].2.len() - 1], w[1].2[0])));
    assert!(near(pieces_length(pieces), 100.0 + 50.0 * std::f64::consts::PI + 100.0));
    // One curve, solved with the arc's curvature.
    assert_eq!(pieces.iter().filter(|(kind, _, _)| *kind != c3d::AlignmentPiece::Line).count(), 1);
    assert!(pieces.iter().any(|(kind, k, _)| *kind != c3d::AlignmentPiece::Line && near(k.abs(), 1.0 / 50.0)));
}

/// A negative bulge arcs the other way: the fixed arc's middle point
/// crosses the chord to the right of the walk.
#[test]
fn a_negative_bulge_arcs_the_other_way() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], -1.0), ([100.0, 100.0], 0.0)], false);
    create(&mut app, handle, 0.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [(elements, _)] = runs.as_slice() else { panic!("one alignment") };
    let arc = elements.iter().find_map(|e| match &e.kind {
        c3d::AlignmentElementKind::FixedArc { start, mid, end } => Some((*start, *mid, *end)),
        _ => None,
    });
    let (start, mid, end) = arc.expect("a fixed arc");
    assert!(near2(start, Vector2::new(100.0, 0.0)));
    assert!(near2(mid, Vector2::new(50.0, 50.0)));
    assert!(near2(end, Vector2::new(100.0, 100.0)));
}

/// A closed polyline's last vertex carries the closing segment's bulge,
/// and the alignment arcs there.
#[test]
fn a_closed_polyline_keeps_its_closing_arc() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0), ([0.0, 100.0], -0.5)], true);
    create(&mut app, handle, 0.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [(elements, pieces)] = runs.as_slice() else { panic!("one alignment") };
    let arc = elements.iter().find_map(|e| match &e.kind {
        c3d::AlignmentElementKind::FixedArc { start, mid, end } => Some((*start, *mid, *end)),
        _ => None,
    });
    let (start, mid, end) = arc.expect("a closing fixed arc");
    assert!(near2(start, Vector2::new(0.0, 100.0)));
    assert!(near2(end, Vector2::new(0.0, 0.0)));
    // The middle point leaves the chord to the walk's right: the centre
    // stands 37.5 to its left, the arc 62.5 from the centre.
    assert!(near2(mid, Vector2::new(25.0, 50.0)));
    // The arc's sweep from its bulge: 4 · atan(½).
    assert!(near(pieces_length(pieces), 300.0 + 100.0 * 1.25 / 2.0 * 4.0 * 0.5_f64.atan()));
}

/// A polyline that starts on an arc still refuses: the first segment has
/// no spanning slot ahead of it.
#[test]
fn a_polyline_starting_on_an_arc_is_refused() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 1.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0)], false);
    let error = create(&mut app, handle, 0.0).expect_err("the polyline is refused");
    assert!(error.contains("cannot start with an arc"));
    assert!(alignments(&app).is_empty());
}

/// A straight polyline is unchanged: fixed lines only, or the radius
/// choice's free arc at the corner.
#[test]
fn a_straight_polyline_stays_all_lines() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0)], false);
    create(&mut app, handle, 0.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [(elements, _)] = runs.as_slice() else { panic!("one alignment") };
    let kinds: Vec<&c3d::AlignmentElementKind> = elements.iter().map(|e| &e.kind).collect();
    assert!(matches!(
        kinds.as_slice(),
        [c3d::AlignmentElementKind::FixedLine { .. }, c3d::AlignmentElementKind::FixedLine { .. }]
    ));

    // The radius choice still rounds a straight corner with a free arc.
    let handle = polyline(&mut app, &[([300.0, 0.0], 0.0), ([400.0, 0.0], 0.0), ([400.0, 100.0], 0.0)], false);
    create(&mut app, handle, 25.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [_, run] = runs.as_slice() else { panic!("two alignments") };
    let (elements, _) = run;
    assert_eq!(elements.len(), 3);
    assert!(elements.iter().any(|e| matches!(&e.kind, c3d::AlignmentElementKind::FreeArc { radius } if near(*radius, 25.0))));
}

/// The radius choice stands down beside a bulged segment: corners the arc
/// touches keep the polyline's geometry, the far corner still rounds.
#[test]
fn the_radius_choice_stands_down_beside_an_arc() {
    let (mut app, _) = app();
    let handle = polyline(
        &mut app,
        &[([0.0, 0.0], 0.0), ([100.0, 0.0], 1.0), ([100.0, 100.0], 0.0), ([200.0, 100.0], 0.0), ([200.0, 200.0], 0.0)],
        false,
    );
    create(&mut app, handle, 25.0).expect("the alignment is created");
    let runs = alignments(&app);
    let [(elements, _)] = runs.as_slice() else { panic!("one alignment") };
    let lines = elements.iter().filter(|e| matches!(&e.kind, c3d::AlignmentElementKind::FixedLine { .. })).count();
    let arcs = elements.iter().filter(|e| matches!(&e.kind, c3d::AlignmentElementKind::FixedArc { .. })).count();
    let fillets = elements.iter().filter(|e| matches!(&e.kind, c3d::AlignmentElementKind::FreeArc { .. })).count();
    // Three lines (the bulged segment gets none), the fixed arc, and one
    // free arc at the corner away from it.
    assert_eq!(lines, 3);
    assert_eq!(arcs, 1);
    assert_eq!(fillets, 1);
}
