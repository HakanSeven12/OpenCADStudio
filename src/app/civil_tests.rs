//! The civil commands carried out: `CREATEALIGNMENT` turns a bulged polyline
//! into an alignment of fixed lines and fixed arcs.

use crate::app::OpenCADStudio;
use crate::entities::civil as cv;
use crate::modules::surface::command::SurfaceRequest;
use document::entities::{LwPolyline, LwVertex};
use document::types::Vector2;
use document::{classes::aec::civil as c3d, EntityType, Handle};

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
                document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_ALIGNMENT" => {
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

/// A civil command carried out with the selections, points, values and texts given.
fn run(
    app: &mut OpenCADStudio,
    command: &'static str,
    objects: [Vec<Handle>; 3],
    points: &[[f64; 3]],
    values: &[(&'static str, f64)],
    texts: &[(&'static str, &str)],
) -> Result<String, String> {
    run_at(app.active_tab, app, command, objects, points, values, texts)
}

fn run_at(
    i: usize,
    app: &mut OpenCADStudio,
    command: &'static str,
    objects: [Vec<Handle>; 3],
    points: &[[f64; 3]],
    values: &[(&'static str, f64)],
    texts: &[(&'static str, &str)],
) -> Result<String, String> {
    let req = SurfaceRequest {
        command,
        objects,
        picks: Default::default(),
        points: points.iter().map(|p| glam::DVec3::new(p[0], p[1], p[2])).collect(),
        values: values.iter().copied().collect(),
        texts: texts.iter().map(|(k, v)| (*k, v.to_string())).collect(),
    };
    app.civil(i, &req)
}

/// The handles of the drawing's civil entities of class `dxf`, in creation order.
fn civil_of(app: &OpenCADStudio, dxf: &str) -> Vec<Handle> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == dxf => Some(x.common.handle),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The arch entity data of `handle`.
fn arch_data(app: &OpenCADStudio, handle: Handle) -> &document::classes::ToolsetEntity {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => a,
            _ => panic!("not arch"),
        },
        _ => panic!("missing"),
    }
}

/// A site is created by name with its description, and the next one is
/// named anew: site names are unique.
#[test]
fn a_site_is_created_and_the_next_one_named_anew() {
    let (mut app, _) = app();
    run(&mut app, "CREATESITE", Default::default(), &[], &[], &[("description", "The first site")]).expect("the site is created");
    run(&mut app, "CREATESITE", Default::default(), &[], &[], &[]).expect("the second site is created");
    let sites = civil_of(&app, "AECC_PARCEL");
    let names: Vec<String> = sites.iter().map(|h| arch_data(&app, *h).decode().strings[2].clone()).collect();
    assert!(names.iter().any(|n| n == "Site 1"));
    assert!(names.iter().any(|n| n.starts_with("Site ")));
    assert!(names.iter().all(|n| n != "Site 1" || names.iter().filter(|o| *o == n).count() == 1));
    let described = sites.iter().map(|h| arch_data(&app, *h).decode().strings[3].clone()).collect::<Vec<_>>();
    assert!(described.iter().any(|d| d == "The first site"));
}

/// Grading Group Properties writes a changed name with Apply, one undo
/// takes it back, and a name another group has is refused.
#[test]
fn grading_group_properties_renames_the_group() {
    use crate::ui::window::grading_dialogs::{GradingDialogMsg as G, GradingWindow};
    let (mut app, i) = app();
    let doc = &mut app.tabs[i].scene.session.document;
    let group = c3d::create::add_grading_group_named(doc, "Pond").unwrap();
    c3d::create::add_grading_group_named(doc, "Ramp").unwrap();
    let name = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.objects.get(&group) {
        Some(document::objects::ObjectType::Civil(a)) => match a.grading_group() {
            Some(c3d::GradingGroupRecord::Group(g)) => g.name,
            _ => panic!("not a group"),
        },
        _ => panic!("missing"),
    };
    let error = |app: &OpenCADStudio| match app.dialogs.grading_dialogs.windows.last() {
        Some(GradingWindow::GroupProps(w)) => w.error.clone(),
        _ => panic!("the window closed"),
    };
    app.open_group_props(group.value());
    let _ = app.on_grading_dialog(G::Name(" Basin ".into()));
    let _ = app.on_grading_dialog(G::Apply);
    assert_eq!((name(&app).as_str(), error(&app)), ("Basin", None));
    for refused in ["Ramp", "  "] {
        let _ = app.on_grading_dialog(G::Name(refused.into()));
        let _ = app.on_grading_dialog(G::Apply);
        assert!(error(&app).is_some());
        assert_eq!(name(&app), "Basin");
    }
    // A refused value takes no undo entry away.
    app.undo_active_tab();
    assert_eq!(name(&app), "Pond");
}

/// A drawing without a survey figure has no survey database to join: the
/// command names that instead of writing a record that cannot load.
#[test]
fn a_survey_figure_needs_the_drawing_s_own_survey_database() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0), ([0.0, 100.0], 0.0)], true);
    let error = run(&mut app, "CREATESURVEYFIGURE", [vec![handle], Vec::new(), Vec::new()], &[], &[], &[]).expect_err("the figure is refused");
    assert!(error.contains("survey database"), "{error}");
}

/// A polyline with arcs is not a survey figure yet.
#[test]
fn a_survey_figure_of_arcs_is_refused() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.5), ([100.0, 100.0], 0.0), ([0.0, 100.0], 0.0)], true);
    let error = run(&mut app, "CREATESURVEYFIGURE", [vec![handle], Vec::new(), Vec::new()], &[], &[], &[]).expect_err("the figure is refused");
    assert!(error.contains("arcs"), "{error}");
}

/// A mass haul line joins the sample line group over the typed curve,
/// against the drawing's mass haul line style; without a style it is
/// named.
#[test]
fn a_mass_haul_line_is_written_against_its_style() {
    let (mut app, i) = app();
    // The stub style the codec's own writer tests place: a record of the
    // style's class the drawing carries (a real one opens with a drawing
    // that has mass haul styles).
    let doc = &mut app.tabs[i].scene.session.document;
    let style = doc.allocate_handle();
    doc.objects.insert(
        style,
        document::objects::ObjectType::Civil(document::classes::ToolsetObject::new("AECC_MASS_HAUL_LINE_STYLE", style, Handle::NULL)),
    );
    let (group, _) = {
        let doc = &mut app.tabs[i].scene.session.document;
        let al = c3d::add_alignment(doc, "AL-MH", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
        let g = c3d::add_sample_line_group(doc, al, "SLG-MH", None).unwrap();
        (g, al)
    };
    let line = run_at(
        i,
        &mut app,
        "CREATEMASSHAULLINE",
        [vec![group], Vec::new(), Vec::new()],
        &[[0.0, 0.0, 0.0], [100.0, 500.0, 0.0], [200.0, 250.0, 0.0]],
        &[("free_haul", 50.0)],
        &[],
    )
    .expect("the mass haul line is created");
    assert!(line.contains("Mass Haul Line 1"), "{line}");
    let lines = civil_of(&app, "AECC_MASSHAULLINE");
    assert_eq!(lines.len(), 1);
    // Three curve points behind the record's count word.
    let data = arch_data(&app, lines[0]);
    assert_eq!(data.decode().strings.first().map(String::as_str), Some("AeccImpMassHaulLine"));
}

/// Without a mass haul line style the command names it.
#[test]
fn a_mass_haul_line_needs_its_style() {
    let (mut app, i) = app();
    let (group, _) = {
        let doc = &mut app.tabs[i].scene.session.document;
        let al = c3d::add_alignment(doc, "AL-MH2", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
        let g = c3d::add_sample_line_group(doc, al, "SLG-MH2", None).unwrap();
        (g, al)
    };
    let error = run_at(i, &mut app, "CREATEMASSHAULLINE", [vec![group], Vec::new(), Vec::new()], &[[0.0, 0.0, 0.0], [100.0, 5.0, 0.0]], &[], &[])
        .expect_err("the line is refused");
    assert!(error.contains("mass haul line style"), "{error}");
}

/// An alignment's major station group labels the stations between its
/// begin and end marks.
#[test]
fn an_alignment_label_group_labels_the_stations() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0)], false);
    create(&mut app, handle, 0.0).expect("the alignment is created");
    let alignment = civil_of(&app, "AECC_ALIGNMENT")[0];
    run(&mut app, "ADDALIGNMENTLABELGROUP", [vec![alignment], Vec::new(), Vec::new()], &[], &[("increment", 25.0)], &[]).expect("the label group is added");
    let groups = civil_of(&app, "AECC_ALIGNMENT_STATION_LABEL_GROUP");
    assert_eq!(groups.len(), 1);
    let stations = arch_data(&app, groups[0]).label_stations();
    assert_eq!(stations, vec![25.0, 50.0, 75.0]);
}

/// The profile's label group names the profile, its style and the view it
/// labels in.
#[test]
fn a_profile_label_group_joins_its_profile_and_view() {
    let (mut app, i) = app();
    let (profile, view) = {
        let doc = &mut app.tabs[i].scene.session.document;
        let al = c3d::add_alignment(doc, "AL-PV", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
        let profile = c3d::add_profile(doc, al, "PF-PV", &[Vector2::new(0.0, 100.0), Vector2::new(200.0, 104.0), Vector2::new(400.0, 100.0)], &[0.0], None).unwrap();
        let view = c3d::add_profile_view(doc, al, "PV-PV", Vector2::new(0.0, 0.0), None).unwrap();
        (profile, view)
    };
    run_at(i, &mut app, "ADDPROFILELABELGROUP", [vec![profile], vec![view], Vec::new()], &[], &[], &[("kind", "Stations")]).expect("the label group is added");
    let groups = civil_of(&app, "AECC_VALIGNMENT_STATION_LABEL_GROUP");
    assert_eq!(groups.len(), 1);
    let refs = arch_data(&app, groups[0]).typed_handles();
    assert_eq!(refs[2], (profile.value(), 4));
    assert_eq!(refs[3].1, 5);
    assert_eq!(refs[4], (view.value(), 4));
}

/// A section view gains its data band: the corpus's edges around the
/// view's offsets.
#[test]
fn a_section_view_gains_a_data_band() {
    let (mut app, i) = app();
    let view = {
        let doc = &mut app.tabs[i].scene.session.document;
        let al = c3d::add_alignment(doc, "AL-SB", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
        let g = c3d::add_sample_line_group(doc, al, "SLG-SB", None).unwrap();
        let line = c3d::add_sample_line(doc, g, "SL-SB", 20.0, 10.0, 10.0, None).unwrap();
        c3d::add_section_view(doc, line, "SV-SB", Vector2::new(0.0, 0.0), None).unwrap()
    };
    run_at(i, &mut app, "ADDSECTIONBAND", [vec![view], Vec::new(), Vec::new()], &[], &[], &[]).expect("the band is added");
    assert_eq!(civil_of(&app, "AECC_SECTIONDATABAND_LABELGROUP").len(), 1);
}

/// A lot line gains its label at the typed segment and fraction.
#[test]
fn a_lot_line_gains_its_label() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0), ([0.0, 100.0], 0.0)], true);
    run(&mut app, "CREATEPARCEL", [vec![handle], Vec::new(), Vec::new()], &[], &[], &[]).expect("the parcel is created");
    let lines = civil_of(&app, "AECC_PARCEL_SEGMENT");
    assert!(!lines.is_empty(), "the lot line exists");
    let made = run(
        &mut app,
        "ADDPARCELSEGMENTLABEL",
        [vec![lines[0]], Vec::new(), Vec::new()],
        &[[50.0, 0.0, 0.0]],
        &[("segment", 0.0), ("fraction", 0.5)],
        &[],
    )
    .expect("the label is added");
    assert!(made.contains("added"), "{made}");
    assert_eq!(civil_of(&app, "AECC_PARCEL_SEGMENT_LABEL").len(), 1);
}

/// A segment label rides the drawing's own general segment label's form;
/// a drawing without one is named.
#[test]
fn a_segment_label_needs_the_drawing_s_own_form() {
    let (mut app, _) = app();
    let handle = polyline(&mut app, &[([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0)], false);
    run(&mut app, "CREATEFEATURELINE", [vec![handle], Vec::new(), Vec::new()], &[], &[], &[]).expect("the feature line is created");
    let line = civil_of(&app, "AECC_FEATURE_LINE")[0];
    let error = run(&mut app, "ADDSEGMENTLABEL", [vec![line], Vec::new(), Vec::new()], &[], &[("station", 10.0)], &[]).expect_err("the label is refused");
    assert!(error.contains("general segment label"), "{error}");
}

/// A network part's name row renames the part in its record.
#[test]
fn a_network_part_s_name_is_set_in_its_record() {
    let (mut app, _) = app();
    run(&mut app, "CREATEPIPENETWORK", Default::default(), &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]], &[], &[]).expect("the network is created");
    let structures = civil_of(&app, "AECC_STRUCTURE");
    assert_eq!(structures.len(), 2);
    let i = app.active_tab;
    let name = {
        let doc = &mut app.tabs[i].scene.session.document;
        c3d::set_network_part_name(doc, structures[0], "Inlet 1").expect("the part is renamed");
        let doc = &app.tabs[i].scene.session.document;
        doc.get_entity(structures[0])
            .and_then(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => a.network_part_name(),
                    _ => None,
                },
                _ => None,
            })
            .expect("the name reads back")
    };
    assert_eq!(name, "Inlet 1");
}

/// A TIN surface over the square 0..100 m (local to E 500,000 / N 6,000,000)
/// of `n` by `n` cells at `z(x, y)` (local).
fn grid_surface(app: &mut OpenCADStudio, name: &str, n: usize, z: impl Fn(f64, f64) -> f64) -> Handle {
    holed_surface(app, name, n, z, |_, _| true)
}

/// [`grid_surface`] of the cells `(i, j)` that `there` keeps.
fn holed_surface(app: &mut OpenCADStudio, name: &str, n: usize, z: impl Fn(f64, f64) -> f64, there: impl Fn(usize, usize) -> bool) -> Handle {
    let (e, north) = (500_000.0, 6_000_000.0);
    let at = |i: usize, j: usize| {
        let (x, y) = (100.0 * i as f64 / n as f64, 100.0 * j as f64 / n as f64);
        document::types::Vector3::new(e + x, north + y, z(x, y))
    };
    let vertices: Vec<_> = (0..=n).flat_map(|i| (0..=n).map(move |j| (i, j))).map(|(i, j)| at(i, j)).collect();
    let id = |i: usize, j: usize| i * (n + 1) + j;
    let triangles: Vec<[usize; 3]> = (0..n)
        .flat_map(|i| (0..n).map(move |j| (i, j)))
        .filter(|(i, j)| there(*i, *j))
        .flat_map(|(i, j)| [[id(i, j), id(i + 1, j), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i, j + 1)]])
        .collect();
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    c3d::add_tin_surface_from_triangles(doc, name, &vertices, &triangles, &vec![false; triangles.len()], None).expect("the surface is written")
}

/// The surface intersections in the drawing: each reference and the 3D
/// polylines of its block.
fn intersections(app: &OpenCADStudio) -> Vec<(Handle, Vec<document::entities::Polyline3D>)> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities()
        .filter(|e| crate::scene::surface_intersect::link_of(e).is_some())
        .map(|e| {
            let EntityType::Insert(insert) = e else { unreachable!() };
            let record = doc.block_records.iter().find(|r| r.name == insert.block_name).expect("its block");
            let strings = record
                .entity_handles
                .iter()
                .filter_map(|h| match doc.get_entity(*h) {
                    Some(EntityType::Polyline3D(p)) => Some(p.as_ref().clone()),
                    _ => None,
                })
                .collect();
            (insert.common.handle, strings)
        })
        .collect()
}

/// Two surfaces crossing along x = 50 m: A rises 1 % east, B is flat 0.5 m
/// above A's west edge.
fn crossing_surfaces(app: &mut OpenCADStudio) -> (Handle, Handle) {
    let a = grid_surface(app, "A", 10, |x, _| 100.0 + 0.01 * x);
    let b = grid_surface(app, "B", 7, |_, _| 100.5);
    (a, b)
}

#[test]
fn surfaceintersect_draws_the_crossing_as_one_live_object() {
    let (mut app, _) = app();
    let (a, b) = crossing_surfaces(&mut app);
    let message = run(&mut app, "SURFACEINTERSECT", [vec![a], vec![b], Vec::new()], &[], &[], &[]).expect("the intersection is created");
    assert!(message.contains("1 string(s), 0 closed"), "{message}");
    let made = intersections(&app);
    assert_eq!(made.len(), 1);
    let (insert, strings) = &made[0];
    assert_eq!(strings.len(), 1);
    for v in &strings[0].vertices {
        assert!((v.position.x - 500_050.0).abs() < 1e-6 && (v.position.z - 100.5).abs() < 1e-9, "{:?}", v.position);
    }
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let link = crate::scene::surface_intersect::link_of(doc.get_entity(*insert).unwrap()).unwrap();
    assert_eq!((link.a, link.b), (a, b));
    // The same surface twice, or no second surface, is refused.
    assert!(run(&mut app, "SURFACEINTERSECT", [vec![a], vec![a], Vec::new()], &[], &[], &[]).is_err());
    assert!(run(&mut app, "SURFACEINTERSECT", [vec![a], Vec::new(), Vec::new()], &[], &[], &[]).is_err());
    assert_eq!(intersections(&app).len(), 1);
}

#[test]
fn surfaceintersect_is_one_undo_step() {
    let (mut app, _) = app();
    let (a, b) = crossing_surfaces(&mut app);
    run(&mut app, "SURFACEINTERSECT", [vec![a], vec![b], Vec::new()], &[], &[], &[]).unwrap();
    assert_eq!(intersections(&app).len(), 1);
    let _ = app.update(crate::app::Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(intersections(&app).is_empty(), "one UNDO takes the intersection back");
    assert_eq!(civil_of(&app, "AECC_TIN_SURFACE").len(), 2, "the surfaces stay");
}

#[test]
fn refused_surfaceintersect_leaves_no_undo_step() {
    let (mut app, i) = app();
    let (a, _) = crossing_surfaces(&mut app);
    app.finish_pending_history(i);
    let depth = app.tabs[i].history.undo_stack.len();
    assert!(run(&mut app, "SURFACEINTERSECT", [vec![a], vec![a], Vec::new()], &[], &[], &[]).is_err(), "the same surface twice");
    assert!(app.tabs[i].history.pending.is_none(), "a refused command opens no undo step");
    assert!(run(&mut app, "SURFACEINTERSECT", [vec![a], Vec::new(), Vec::new()], &[], &[], &[]).is_err(), "no second surface");
    assert!(app.tabs[i].history.pending.is_none(), "a refused command opens no undo step");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth, "a refused command adds no undo step");
    assert!(intersections(&app).is_empty());
}

#[test]
fn surfaceintersect_follows_an_edited_surface() {
    let (mut app, i) = app();
    let (a, b) = crossing_surfaces(&mut app);
    run(&mut app, "SURFACEINTERSECT", [vec![a], vec![b], Vec::new()], &[], &[], &[]).unwrap();
    // B is raised to 100.8: the crossing moves to x = 80 m.
    let raised = grid_surface(&mut app, "B raised", 7, |_, _| 100.8);
    let doc = &mut app.tabs[i].scene.session.document;
    let mut edited = doc.get_entity(raised).unwrap().clone();
    doc.remove_entity(raised);
    edited.common_mut().handle = b;
    *doc.get_entity_mut(b).unwrap() = edited;
    app.tabs[i].scene.bump_entities(&[(b, crate::scene::ChangeKind::Modified)]);
    let made = intersections(&app);
    assert_eq!(made[0].1.len(), 1);
    for v in &made[0].1[0].vertices {
        assert!((v.position.x - 500_080.0).abs() < 1e-6 && (v.position.z - 100.8).abs() < 1e-9, "{:?}", v.position);
    }
}

#[test]
fn surfaceintersect_explodes_to_plain_3d_polylines() {
    let (mut app, i) = app();
    // A cone through a plane: one closed ring.
    let a = grid_surface(&mut app, "Cone", 20, |x, y| 110.0 - 0.5 * (x - 50.0).hypot(y - 50.0));
    let b = grid_surface(&mut app, "Plane", 3, |_, _| 105.0);
    let message = run(&mut app, "SURFACEINTERSECT", [vec![a], vec![b], Vec::new()], &[], &[], &[]).unwrap();
    assert!(message.contains("1 string(s), 1 closed"), "{message}");
    let (insert, _) = intersections(&app)[0].clone();
    let doc = &app.tabs[i].scene.session.document;
    let pieces = crate::scene::explode::explode_entity(doc.get_entity(insert).unwrap(), doc);
    assert_eq!(pieces.len(), 1);
    let EntityType::Polyline3D(ring) = &pieces[0] else { panic!("not a 3D polyline: {:?}", pieces[0]) };
    assert!(ring.flags.closed);
    assert!(ring.vertices.iter().all(|v| (v.position.z - 105.0).abs() < 1e-9));
    assert!(crate::scene::surface_intersect::link_of(&pieces[0]).is_none(), "the pieces are plain");
}

/// Two 3D strings, the way a design's kerb or edge lines come in.
fn strings(app: &mut OpenCADStudio) -> [Handle; 2] {
    use document::types::Vector3;
    let i = app.active_tab;
    let mut add = |x: f64, z: f64| {
        let line = document::entities::Polyline3D::from_points(vec![Vector3::new(x, 0.0, z), Vector3::new(x, 20.0, z + 0.2), Vector3::new(x, 40.0, z + 0.4)]);
        app.tabs[i].scene.add_entity(EntityType::Polyline3D(Box::new(line)))
    };
    [add(0.0, 100.0), add(8.0, 100.16)]
}

#[test]
fn createsurface_from_breaklines_alone_takes_their_vertices() {
    let (mut app, i) = app();
    let lines = strings(&mut app);
    let message = run(&mut app, "-CREATESURFACE", [Vec::new(), lines.to_vec(), Vec::new()], &[], &[], &[]).expect("strings alone make a surface");
    assert!(message.contains("0 point(s) and 2 breakline(s)"), "{message}");
    let surfaces = civil_of(&app, "AECC_TIN_SURFACE");
    assert_eq!(surfaces.len(), 1);
    let doc = &app.tabs[i].scene.session.document;
    let data = match doc.get_entity(surfaces[0]) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => a.clone(),
            _ => unreachable!(),
        },
        _ => unreachable!(),
    };
    let surface = data.tin_surface().or_else(|| data.tin_snapshot()).expect("the surface decodes");
    let (low, high, _, _, drawn) = crate::app::civil_query::surface_stats(&surface).expect("the surface has triangles");
    assert_eq!(drawn, 4, "the six string vertices make four triangles");
    assert!((low - 100.0).abs() < 1e-9 && (high - 100.56).abs() < 1e-9, "{low} {high}");
}

/// The empty surface of the Create Surface window takes a line, a polyline
/// with an elevation and a 3D polyline, then a boundary (#5801).
#[test]
fn an_empty_surface_is_built_from_lines_and_polylines() {
    let (mut app, i) = app();
    let props = c3d::SurfaceProperties { name: "Ground".into(), description: "Existing".into(), ..Default::default() };
    let shell = c3d::add_tin_surface_with_properties(&mut app.tabs[i].scene.session.document, &props, &[], false).unwrap();
    let line = app.tabs[i].scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 100.0),
        document::types::Vector3::new(0.0, 40.0, 100.0),
    )));
    let flat = polyline(&mut app, &[([20.0, 0.0], 0.0), ([20.0, 40.0], 0.0)], false);
    if let Some(EntityType::LwPolyline(pl)) = app.tabs[i].scene.session.document.get_entity_mut(flat) {
        pl.elevation = 104.0;
    }
    let [_, string] = strings(&mut app);
    let none = Vec::new;
    assert!(run(&mut app, "ADDSURFACEBREAKLINES", [none(), none(), none()], &[], &[], &[]).is_err());
    app.finish_pending_history(i);

    let message = run(&mut app, "ADDSURFACEBREAKLINES", [none(), vec![line, flat, string], none()], &[], &[], &[]).expect("the breaklines are added");
    app.finish_pending_history(i);
    assert!(message.contains("3 breakline(s)") && message.contains("Ground"), "{message}");
    assert_eq!(civil_of(&app, "AECC_TIN_SURFACE"), [shell]);
    let stats = |app: &OpenCADStudio, h: Handle| crate::app::civil_query::surface_stats(&crate::entities::civil::current_tin(&app.tabs[i].scene.session.document, h).unwrap()).unwrap();
    let (low, high, _, _, drawn) = stats(&app, shell);
    assert_eq!((low, high), (100.0, 104.0));
    assert!(drawn >= 4, "{drawn}");
    let strings = arch_data(&app, shell).decode().strings;
    assert!(strings.iter().any(|s| s == "Ground") && strings.iter().any(|s| s == "Existing"), "{strings:?}");

    let ring = polyline(&mut app, &[([-1.0, -1.0], 0.0), ([21.0, -1.0], 0.0), ([21.0, 20.0], 0.0), ([-1.0, 20.0], 0.0)], true);
    run(&mut app, "ADDSURFACEBOUNDARIES", [vec![shell], vec![ring], none()], &[], &[], &[]).expect("the boundary is added");
    app.finish_pending_history(i);
    assert_eq!(arch_data(&app, shell).tin_definitions().unwrap().0.len(), 2);

    // A refused boundary (a drawing point is no line) leaves no undo step.
    let point = app.tabs[i].scene.add_entity(EntityType::Point(document::entities::Point::new()));
    run(&mut app, "ADDSURFACEBOUNDARIES", [vec![shell], vec![point], none()], &[], &[], &[]).expect_err("a point is refused");
    assert!(app.tabs[i].history.pending.is_none());

    app.undo_steps(1);
    assert_eq!(arch_data(&app, shell).tin_definitions().unwrap().0.len(), 1);
    app.undo_steps(1);
    assert!(arch_data(&app, shell).tin_definitions().is_none_or(|(d, _)| d.is_empty()));
    app.redo_steps(1);
    assert_eq!(stats(&app, shell).0, 100.0);
}

/// The points of a point file are outside the drawing: adding a breakline
/// would rebuild the surface without them.
#[test]
fn a_surface_of_a_point_file_takes_no_breaklines() {
    let (mut app, i) = app();
    let doc = &mut app.tabs[i].scene.session.document;
    let at = document::types::Vector3::new;
    let surface = c3d::add_tin_surface(doc, "Ground", &[at(0.0, 0.0, 0.0), at(50.0, 0.0, 1.0), at(0.0, 50.0, 2.0)], None).unwrap();
    // The format is any object of the drawing here.
    let format = doc.objects.iter().find(|(_, o)| matches!(o, document::objects::ObjectType::Civil(_))).map(|(h, _)| *h).unwrap();
    c3d::add_tin_surface_point_file(doc, surface, "survey.csv", format, &[at(200.0, 0.0, 5.0)], 0, 0).unwrap();
    let before = arch_data(&app, surface).clone();
    let [line, _] = strings(&mut app);
    let error = run(&mut app, "ADDSURFACEBREAKLINES", [vec![surface], vec![line], Vec::new()], &[], &[], &[]).expect_err("the file's points would be lost");
    assert!(error.contains("outside the drawing"), "{error}");
    assert_eq!(*arch_data(&app, surface), before);
}

#[test]
fn createsurface_with_no_points_and_no_breaklines_is_refused() {
    let (mut app, i) = app();
    app.finish_pending_history(i);
    let error = run(&mut app, "-CREATESURFACE", [Vec::new(), Vec::new(), Vec::new()], &[], &[], &[]).expect_err("nothing to build from");
    assert!(error.contains("three or more points"), "{error}");
    assert!(civil_of(&app, "AECC_TIN_SURFACE").is_empty());
    assert!(app.tabs[i].history.pending.is_none(), "a refused command opens no undo step");
}

/// A fitting goes into the network of the pressure part picked, at the
/// point given; a plan label without a saved label of its class to take
/// the form from is refused by name, with nothing written (#2752).
#[test]
fn a_fitting_joins_the_picked_part_network_and_a_label_needs_a_saved_form() {
    let (mut app, _) = app();
    run(&mut app, "CREATEPRESSURENETWORK", Default::default(), &[[0.0, 0.0, 0.0], [50.0, 0.0, 0.0]], &[], &[]).expect("the network is created");
    let pipe = civil_of(&app, "AECC_PRESSUREPIPE")[0];
    let valve = c3d::pressure_part_descriptions().into_iter().find(|d| d.contains("valve")).expect("a valve size");
    run(&mut app, "ADDPRESSUREPART", [vec![pipe], Vec::new(), Vec::new()], &[[50.0, 0.0, 0.0]], &[("rotation", 90.0)], &[("part", valve)]).expect("the valve is added");
    let added = civil_of(&app, "AECC_APPURTENANCE");
    assert_eq!(added.len(), 1);
    assert_eq!(arch_data(&app, added[0]).typed_handles()[0].0, arch_data(&app, pipe).typed_handles()[0].0);

    run(&mut app, "CREATEPIPENETWORK", Default::default(), &[[0.0, 10.0, 0.0], [100.0, 10.0, 0.0]], &[], &[]).expect("the network is created");
    let pipes = civil_of(&app, "AECC_PIPE");
    let error = run(&mut app, "ADDNETWORKPARTPLANLABEL", [pipes, Vec::new(), Vec::new()], &[], &[], &[]).expect_err("no saved form");
    assert!(error.contains("AECC_PIPE_LABEL"), "{error}");
    assert!(civil_of(&app, "AECC_PIPE_LABEL").is_empty());
}

/// Two surfaces on the same 10 m slope, the first selected.
fn styled_surfaces(app: &mut OpenCADStudio) -> (Handle, Handle) {
    let a = grid_surface(app, "Ground", 4, |x, _| x / 10.0);
    let b = grid_surface(app, "Design", 4, |x, _| x / 10.0 + 1.0);
    let i = app.active_tab;
    app.tabs[i].scene.session.selection_set.selected = [a].into_iter().collect();
    app.refresh_properties();
    (a, b)
}

fn intervals_of(app: &OpenCADStudio, surface: Handle) -> (f64, f64) {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    crate::entities::civil::surface_style_intervals(doc, c3d::surface_style(doc, surface).unwrap()).unwrap()
}

fn contours_of(app: &OpenCADStudio, surface: Handle) -> usize {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let EntityType::Extended(x) = doc.get_entity(surface).unwrap() else { panic!() };
    let document::entities::ExtendedEntityData::Civil(data) = &x.data else { panic!() };
    crate::entities::civil::surface_contours(data, surface, doc).len()
}

fn type_interval(app: &mut OpenCADStudio, field: &'static str, text: &str) {
    let i = app.active_tab;
    app.tabs[i].properties.edit_buf.insert(crate::ui::properties::FieldKey::Geom(field), text.into());
    let _ = app.on_prop_geom_commit(field);
}

fn undo(app: &mut OpenCADStudio) {
    let _ = app.update(crate::app::Message::History(crate::ui::messages::HistoryMsg::Undo));
}

#[test]
fn a_surface_s_properties_show_its_style() {
    let (mut app, i) = app();
    let (a, _) = styled_surfaces(&mut app);
    let doc = &app.tabs[i].scene.session.document;
    let rows: Vec<_> = crate::entities::civil::properties(doc.get_entity(a).unwrap(), doc).into_iter().flat_map(|s| s.props).collect();
    for field in [cv::SURFACE_STYLE, cv::SURFACE_STYLE_TRIANGLES, cv::SURFACE_STYLE_BORDER, cv::SURFACE_STYLE_CONTOURS, cv::SURFACE_MINOR_INTERVAL, cv::SURFACE_MAJOR_INTERVAL] {
        assert_eq!(rows.iter().filter(|r| r.field == field).count(), 1, "{field}");
    }
    let styles = cv::surface_style_choices(doc);
    assert_eq!(styles.iter().map(|s| s.1).collect::<Vec<_>>(), [c3d::surface_style(doc, a).unwrap()], "the collection of the styles is not listed");
}

#[test]
fn contour_intervals_typed_in_properties_change_the_style() {
    let (mut app, i) = app();
    let (a, b) = styled_surfaces(&mut app);
    let _ = app.on_prop_geom_choice_changed(cv::SURFACE_STYLE_CONTOURS, "Yes".into());
    let before = (intervals_of(&app, a), contours_of(&app, a));
    type_interval(&mut app, cv::SURFACE_MINOR_INTERVAL, "0.5");
    assert_eq!(intervals_of(&app, a).0, 0.5);
    assert!(contours_of(&app, a) > before.1, "closer contours are drawn");
    assert_eq!(intervals_of(&app, b), intervals_of(&app, a), "the style is shared");
    undo(&mut app);
    assert_eq!((intervals_of(&app, a), contours_of(&app, a)), before, "one UNDO takes it back");

    // A minor interval the major one is no multiple of takes a new major.
    type_interval(&mut app, cv::SURFACE_MINOR_INTERVAL, "0.3");
    assert_eq!(intervals_of(&app, a), (0.3, 1.5));
    type_interval(&mut app, cv::SURFACE_MAJOR_INTERVAL, "3");
    assert_eq!(intervals_of(&app, a), (0.3, 3.0));

    // Refused, with no undo step: not a multiple, no number, far too close.
    app.finish_pending_history(i);
    let depth = app.tabs[i].history.undo_stack.len();
    for (field, text) in [(cv::SURFACE_MAJOR_INTERVAL, "1"), (cv::SURFACE_MINOR_INTERVAL, "-1"), (cv::SURFACE_MINOR_INTERVAL, "0"), (cv::SURFACE_MINOR_INTERVAL, "0.0001")] {
        type_interval(&mut app, field, text);
        assert_eq!(intervals_of(&app, a), (0.3, 3.0), "{text}");
    }
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
}

#[test]
fn a_surface_takes_its_own_copy_of_a_style_and_goes_back() {
    let (mut app, i) = app();
    let (a, b) = styled_surfaces(&mut app);
    let style = |app: &OpenCADStudio, h: Handle| c3d::surface_style(&app.tabs[i].scene.session.document, h).unwrap();
    let shared = style(&app, a);
    let _ = app.on_prop_geom_choice_changed(cv::SURFACE_STYLE, cv::new_surface_style_entry());
    let own = style(&app, a);
    assert_ne!(own, shared);
    assert_eq!(style(&app, b), shared);
    let old = intervals_of(&app, b);
    type_interval(&mut app, cv::SURFACE_MINOR_INTERVAL, "0.25");
    assert_eq!((intervals_of(&app, a).0, intervals_of(&app, b)), (0.25, old), "only this surface changes");

    let name = cv::surface_style_choices(&app.tabs[i].scene.session.document).into_iter().find(|s| s.1 == shared).unwrap().0;
    let _ = app.on_prop_geom_choice_changed(cv::SURFACE_STYLE, name);
    assert_eq!(style(&app, a), shared);
    undo(&mut app);
    assert_eq!(style(&app, a), own);
}

#[test]
fn triangles_border_and_contours_are_shown_and_hidden() {
    let (mut app, i) = app();
    let (a, _) = styled_surfaces(&mut app);
    for field in [cv::SURFACE_STYLE_TRIANGLES, cv::SURFACE_STYLE_BORDER, cv::SURFACE_STYLE_CONTOURS] {
        for on in ["No", "Yes", "No"] {
            let _ = app.on_prop_geom_choice_changed(field, on.into());
            let doc = &app.tabs[i].scene.session.document;
            let row = cv::properties(doc.get_entity(a).unwrap(), doc).into_iter().flat_map(|s| s.props).find(|r| r.field == field).unwrap();
            assert!(matches!(row.value, crate::scene::model::object::PropValue::Choice { ref selected, .. } if selected == on), "{field} {on}");
        }
    }
    assert_eq!(contours_of(&app, a), 0);
}

/// A plugin copies a surface style under a new name (API v80, #4133).
#[test]
fn a_plugin_duplicates_a_civil_style_under_a_new_name() {
    use ocs_plugin_api::host::TableOperation;
    let (mut app, i) = app();
    let (a, _) = styled_surfaces(&mut app);
    let style = c3d::surface_style(&app.tabs[i].scene.session.document, a).unwrap();
    let names = |app: &OpenCADStudio| cv::surface_style_choices(&app.tabs[i].scene.session.document);
    let before = names(&app).len();
    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    let copy = host
        .table_operation(TableOperation::CivilStyleDuplicate { style, name: "Contours 1m".into() })
        .expect("the style is copied");
    let refused = host.table_operation(TableOperation::CivilStyleDuplicate { style, name: "Contours 1m".into() });
    assert!(refused.is_err(), "a name the collection has is refused");
    let styles = names(&app);
    assert_eq!(styles.len(), before + 1);
    assert!(styles.iter().any(|s| s.0 == "Contours 1m" && s.1 == copy));
    assert_eq!(c3d::surface_style(&app.tabs[i].scene.session.document, a), Some(style), "the surface keeps its style");
}

/// Properties and a plugin (API v102) give an alignment and a profile
/// another style, each in one undo step (#4133).
#[test]
fn an_alignment_and_a_profile_take_another_style() {
    use ocs_plugin_api::host::TableOperation;
    let (mut app, i) = app();
    let doc = &mut app.tabs[i].scene.session.document;
    let al = c3d::add_alignment(doc, "AL", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
    let pr = c3d::add_profile(doc, al, "PF", &[Vector2::new(0.0, 100.0), Vector2::new(400.0, 104.0)], &[], None).unwrap();
    let styles = |app: &OpenCADStudio| {
        let doc = &app.tabs[i].scene.session.document;
        (c3d::alignment_style(doc, al).unwrap(), c3d::profile_style(doc, pr).unwrap())
    };
    let old = styles(&app);
    let doc = &mut app.tabs[i].scene.session.document;
    let red = c3d::duplicate_style(doc, old.0, "Red", "me", 1.8e9).unwrap();
    let steep = c3d::duplicate_style(doc, old.1, "Steep", "me", 1.8e9).unwrap();

    for (h, field, name, new) in [(al, cv::ALIGNMENT_STYLE, "Red", (red, old.1)), (pr, cv::PROFILE_STYLE, "Steep", (old.0, steep))] {
        app.tabs[i].scene.session.selection_set.selected = [h].into_iter().collect();
        app.refresh_properties();
        let _ = app.on_prop_geom_choice_changed(field, name.into());
        assert_eq!(styles(&app), new, "{name}");
        let doc = &app.tabs[i].scene.session.document;
        let row = cv::properties(doc.get_entity(h).unwrap(), doc).into_iter().flat_map(|s| s.props).find(|r| r.field == field).unwrap();
        assert!(matches!(row.value, crate::scene::model::object::PropValue::Choice { ref selected, ref options } if selected == name && options.len() == 2));
        undo(&mut app);
        assert_eq!(styles(&app), old);
    }

    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    assert_eq!(host.table_operation(TableOperation::CivilAlignmentStyleSet { alignment: al, style: red }), Ok(al));
    assert_eq!(host.table_operation(TableOperation::CivilProfileStyleSet { profile: pr, style: steep }), Ok(pr));
    assert!(host.table_operation(TableOperation::CivilAlignmentStyleSet { alignment: al, style: steep }).is_err());
    assert_eq!(styles(&app), (red, steep));
}

/// A plugin changes what a style draws with: a component's colour, layer and
/// linetype, a point's marker, a label's text and a profile view's
/// exaggeration (API v102, #4133).
#[test]
fn a_plugin_changes_what_civil_styles_draw_with() {
    use document::types::Color;
    use ocs_plugin_api::host::{CivilStyleComponent, TableOperation as Op};
    let (mut app, i) = app();
    let (a, _) = styled_surfaces(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let surface = c3d::surface_style(doc, a).unwrap();
    let al = c3d::add_alignment(doc, "AL", &[Vector2::new(0.0, 0.0), Vector2::new(400.0, 0.0)], None).unwrap();
    c3d::add_profile(doc, al, "PF", &[Vector2::new(0.0, 100.0), Vector2::new(400.0, 104.0)], &[], None).unwrap();
    c3d::add_profile_view(doc, al, "PV", Vector2::new(0.0, 0.0), None).unwrap();
    let view_style = c3d::add_profile_view_style(doc, "Tall", 5.0).unwrap();
    let label = c3d::add_point_label_style(doc, "Label", |_| {}).unwrap();
    let before = c3d::style_display(doc, surface).unwrap();
    let depth = app.tabs[i].history.undo_stack.len();

    let change = |component| Op::CivilStyleDisplaySet { style: surface, components: vec![component], marker_kind: None, marker_size: None };
    let red = CivilStyleComponent { index: 3, color: Some(Color::Index(1)), layer: Some("0".into()), linetype: Some("continuous".into()), lineweight: Some(50), ..Default::default() };
    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    assert_eq!(host.table_operation(change(red.clone())), Ok(surface));
    for wrong in [
        change(CivilStyleComponent { layer: Some("nowhere".into()), ..red.clone() }),
        change(CivilStyleComponent { linetype: Some("nowhere".into()), ..red.clone() }),
        change(CivilStyleComponent { index: 99, ..red.clone() }),
        Op::CivilStyleDisplaySet { style: surface, components: vec![], marker_kind: Some(2), marker_size: None },
        Op::CivilStyleDisplaySet { style: surface, components: vec![], marker_kind: None, marker_size: None },
        Op::CivilLabelStyleTextSet { style: label, component: Some(99), height: Some(1.0), color: None, orientation: None },
        Op::CivilLabelStyleTextSet { style: surface, component: None, height: Some(1.0), color: None, orientation: None },
        Op::CivilProfileViewStyleExaggerationSet { style: view_style, exaggeration: 0.0 },
    ] {
        assert!(host.table_operation(wrong.clone()).is_err(), "{wrong:?}");
    }
    assert_eq!(host.table_operation(Op::CivilLabelStyleTextSet { style: label, component: None, height: Some(0.005), color: Some(Color::Index(3)), orientation: Some(1) }), Ok(label));
    assert_eq!(host.table_operation(Op::CivilProfileViewStyleExaggerationSet { style: view_style, exaggeration: 20.0 }), Ok(view_style));

    let doc = &app.tabs[i].scene.session.document;
    let mut want = before;
    let line = &mut want.lists[0][3];
    line.color = Color::Index(1);
    line.layer = doc.layers.get("0").unwrap().handle;
    line.linetype = doc.line_types.get("continuous").unwrap().handle;
    line.lineweight = 50;
    assert_eq!(c3d::style_display(doc, surface), Some(want));
    let text = c3d::label_style(doc, label).unwrap();
    assert!(!text.components.is_empty() && text.components.iter().all(|c| c.height == Some(0.005) && c.text_color == Some(Color::Index(3))));
    assert_eq!(text.settings.orientation, Some(1));
    let document::objects::ObjectType::Civil(style) = doc.objects.get(&view_style).unwrap() else { panic!() };
    assert_eq!(style.profile_view_style_settings().unwrap().vertical_exaggeration, 20.0);
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 3, "one undo step for each change, none for a refusal");
}

/// A surface and an alignment state no box in their records: a query gives
/// the box of their triangles and their drawn line, not zeros.
#[test]
fn a_query_gives_the_box_of_a_civil_object() {
    let (mut app, _) = app();
    grid_surface(&mut app, "EG", 4, |x, _| 100.0 + x / 10.0);
    let line = polyline(&mut app, &[([10.0, 20.0], 0.0), ([60.0, 20.0], 0.0), ([60.0, 90.0], 0.0)], false);
    create(&mut app, line, 0.0).expect("the alignment is created");
    let mut bounds = |class: &str, axis: usize| {
        let r = app.automation_op(&format!(r#"{{"op":"query","type":"{class}","detail":"full","fields":["bounds"]}}"#));
        let value = |end: &str| r["entities"][0]["bounds"][end][axis].as_f64().unwrap_or(f64::NAN);
        [value("min"), value("max")]
    };
    for (axis, wanted) in [[500_000.0, 500_100.0], [6_000_000.0, 6_000_100.0], [100.0, 110.0]].into_iter().enumerate() {
        let got = bounds("AECC_TIN_SURFACE", axis);
        assert!((got[0] - wanted[0]).abs() < 1e-6 && (got[1] - wanted[1]).abs() < 1e-6, "{axis}: {got:?}");
    }
    for (axis, wanted) in [[10.0, 60.0], [20.0, 90.0]].into_iter().enumerate() {
        let got = bounds("AECC_ALIGNMENT", axis);
        assert!((got[0] - wanted[0]).abs() < 1e-6 && (got[1] - wanted[1]).abs() < 1e-6, "{axis}: {got:?}");
    }
}

/// A road of 100 along x from 50 up to 52, a one-lane assembly and the
/// corridor of the two, which nothing has built.
fn road(app: &mut OpenCADStudio) -> [Handle; 3] {
    use c3d::pkt::{chain, new_part_name, parameter_side, point_delta, PktPackage, PktSide};
    let i = app.active_tab;
    let mut strip = PktPackage::new_package("Strip", &new_part_name("Strip"));
    strip.parameters = vec![parameter_side(PktSide::Right)];
    (strip.flowchart, strip.start) = chain(vec![
        point_delta(1, "P1", None, None, "0", "0", &[]),
        point_delta(2, "P2", Some("P1"), Some(("L1", &["Top"])), "3.5", "-0.07", &["ETW"]),
    ]);
    let source = c3d::PktSource { library: "[ \"C:\\\\Strip.pkt\" ]".into(), path: "C:\\Strip.pkt".into() };
    let doc = &mut app.tabs[i].scene.session.document;
    let alignment = c3d::add_alignment(doc, "Road", &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)], None).unwrap();
    let profile = c3d::add_profile(doc, alignment, "Grade", &[Vector2::new(0.0, 50.0), Vector2::new(100.0, 52.0)], &[], None).unwrap();
    let assembly = c3d::add_assembly(doc, "Section", document::types::Vector3::new(0.0, 50.0, 0.0), None).unwrap();
    c3d::add_pkt_subassembly(doc, assembly, "Lane", &source, &strip, PktSide::Right, &[], None).unwrap();
    let corridor = c3d::add_corridor(doc, "Corridor", "Baseline", "Region", alignment, profile, assembly, None).unwrap();
    [alignment, profile, corridor]
}

/// REBUILDCORRIDOR draws a corridor nothing has built, picks every corridor when none is given,
/// and leaves the drawing unmodified, with no undo step.
#[test]
fn rebuilding_a_corridor_draws_it_and_leaves_the_drawing_alone() {
    let (mut app, i) = app();
    let rebuild = |app: &mut OpenCADStudio| run_at(i, app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]);
    assert!(rebuild(&mut app).is_err(), "no corridor yet");

    let [_, _, corridor] = road(&mut app);
    app.tabs[i].dirty = false;
    let undo = app.tabs[i].history.undo_stack.len();

    let draws = |app: &OpenCADStudio| cv::decoded(arch_data(app, corridor), corridor.value(), &app.tabs[i].scene.session.document).unwrap().polylines.len();
    assert_eq!(draws(&app), 0);
    let message = rebuild(&mut app).unwrap();
    // Every 25 from 0 to 100.
    assert_eq!(message, "Corridor Corridor rebuilt with 5 section(s).");
    assert_eq!(draws(&app), 5 + 1, "a link per section and the edge line");
    assert!(!app.tabs[i].dirty, "nothing to save");
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo, "no undo step");
}

/// The points the corridor draws, in order.
fn corridor_points(app: &OpenCADStudio, corridor: Handle) -> Vec<[f64; 3]> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let drawn = cv::decoded(arch_data(app, corridor), corridor.value(), doc).unwrap();
    drawn.polylines.iter().flat_map(|p| p.points.iter().copied()).collect()
}

fn redo(app: &mut OpenCADStudio) {
    let _ = app.update(crate::app::Message::History(crate::ui::messages::HistoryMsg::Redo));
}

/// Moving a PVI in the profile view and a PI in plan moves the corridor
/// with it; each is one undo step, and undo and redo take the corridor along.
#[test]
fn a_corridor_follows_its_profile_and_alignment_and_one_undo_takes_both_back() {
    let (mut app, i) = app();
    let [alignment, profile, corridor] = road(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let view = c3d::add_profile_view(doc, alignment, "View", Vector2::new(1000.0, 500.0), None).unwrap();
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    let first = corridor_points(&app, corridor);
    let high = |points: &[[f64; 3]]| points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!((high(&first) - 52.0).abs() < 1e-6);
    let steps = app.tabs[i].history.undo_stack.len();

    // The end PVI is picked and placed in the view; its station stays.
    let frame = arch_data(&app, view).profile_view_frame().unwrap();
    let place = |s, z| { let p = frame.to_drawing(s, z); [p.x, p.y, 0.0] };
    let message = run_at(i, &mut app, "EDITPROFILEGEOMETRY", [vec![view], vec![], vec![]], &[place(98.0, 52.2), place(140.0, 56.0)], &[], &[]).unwrap();
    assert_eq!(message, "PVI moved from station 100.000 to 100.000, elevation 56.000.");
    let raised = corridor_points(&app, corridor);
    assert!((high(&raised) - 56.0).abs() < 1e-6, "the corridor went up with its profile");
    undo(&mut app);
    assert_eq!(corridor_points(&app, corridor), first);
    assert_eq!(arch_data(&app, profile).profile_pvis()[1].point.y, 52.0);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
    redo(&mut app);
    assert_eq!(corridor_points(&app, corridor), raised);
    undo(&mut app);

    // Exact values win over the point.
    run_at(i, &mut app, "EDITPROFILEGEOMETRY", [vec![view], vec![], vec![]], &[place(0.0, 50.0), place(0.0, 51.0)], &[("elevation", 45.5)], &[]).unwrap();
    assert_eq!(arch_data(&app, profile).profile_pvis()[0].point.y, 45.5);
    undo(&mut app);

    // The start of the alignment goes 30 aside.
    run_at(i, &mut app, "EDITALIGNMENTGEOMETRY", [vec![alignment], vec![], vec![]], &[[1.0, 1.0, 0.0], [0.0, 30.0, 0.0]], &[], &[]).unwrap();
    let turned = corridor_points(&app, corridor);
    assert!(turned.iter().any(|p| p[0].hypot(p[1] - 30.0) < 1e-6), "the corridor starts at the new point");
    undo(&mut app);
    assert_eq!(corridor_points(&app, corridor), first);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
}

/// A refused edit says why, and leaves neither a change nor an undo step.
#[test]
fn a_refused_geometry_edit_leaves_no_undo_step() {
    let (mut app, i) = app();
    let [alignment, _, _] = road(&mut app);
    let steps = app.tabs[i].history.undo_stack.len();
    let on_itself = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]];
    assert!(run_at(i, &mut app, "EDITALIGNMENTGEOMETRY", [vec![alignment], vec![], vec![]], &on_itself, &[], &[]).is_err());
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps);
}

/// A corridor nothing has built or drawn stays as it is when its profile
/// changes; one made by command draws at once.
#[test]
fn only_a_drawn_corridor_follows_and_a_new_one_is_drawn() {
    let (mut app, i) = app();
    let [alignment, profile, corridor] = road(&mut app);
    app.tabs[i].scene.watch_civil_followers();
    app.tabs[i].scene.bump_entities(&[(profile, crate::scene::ChangeKind::Modified), (alignment, crate::scene::ChangeKind::Modified)]);
    assert_eq!(corridor_points(&app, corridor), [[0.0; 3]; 0]);
    let assembly = civil_of(&app, "AECC_ASSEMBLY")[0];
    run_at(i, &mut app, "CREATECORRIDOR", [vec![alignment], vec![assembly], vec![]], &[], &[], &[]).unwrap();
    let made = civil_of(&app, "AECC_CORRIDOR").into_iter().find(|h| *h != corridor).unwrap();
    assert!(!corridor_points(&app, made).is_empty(), "drawn as it is made");
}

/// A corridor's surfaces are worked out with it: the commands that read
/// surfaces find them, they follow the profile, and undo takes them back.
#[test]
fn a_corridors_surfaces_give_volumes_and_follow_its_profile() {
    use c3d::pkt::{chain, new_part_name, parameter_side, point_delta, PktPackage, PktSide};
    let (mut app, i) = app();
    let [alignment, profile, _] = road(&mut app);
    // A lane 3.5 wide with a base under it, 0.5 deep at the centre line.
    let mut strip = PktPackage::new_package("Paved", &new_part_name("Paved"));
    strip.parameters = vec![parameter_side(PktSide::Right)];
    (strip.flowchart, strip.start) = chain(vec![
        point_delta(1, "P1", None, None, "0", "0", &[]),
        point_delta(2, "P2", Some("P1"), Some(("L1", &["Top"])), "3.5", "-0.07", &["ETW"]),
        point_delta(3, "P3", Some("P2"), Some(("L2", &["Datum"])), "-3.5", "-0.43", &[]),
    ]);
    let source = c3d::PktSource { library: "[ \"C:\\\\Paved.pkt\" ]".into(), path: "C:\\Paved.pkt".into() };
    let doc = &mut app.tabs[i].scene.session.document;
    let assembly = c3d::add_assembly(doc, "Paved", document::types::Vector3::new(0.0, 80.0, 0.0), None).unwrap();
    c3d::add_pkt_subassembly(doc, assembly, "Paved", &source, &strip, PktSide::Right, &[], None).unwrap();
    app.tabs[i].scene.watch_civil_followers();
    run_at(i, &mut app, "CREATECORRIDOR", [vec![alignment], vec![assembly], vec![]], &[], &[], &[("surfaces", "Top and Datum")]).unwrap();

    // Only the corridor defines them so far: the drawing has no object.
    let doc = &app.tabs[i].scene.session.document;
    assert!(crate::app::commands::surfaces::surfaces(doc).is_empty());
    let made = crate::entities::corridor::unplaced_surfaces(doc);
    let named = |end: &str| made.iter().map(|s| s.0.clone()).find(|n| n.ends_with(end)).unwrap();
    let (top, datum) = (named("Top"), named("Datum"));
    let level = |app: &OpenCADStudio, y: f64| {
        let made = crate::entities::corridor::unplaced_surfaces(&app.tabs[i].scene.session.document);
        cv::engine_tin_of(&made.iter().find(|s| s.0 == top).unwrap().1).elevations().at(50.0, y)
    };
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-6);
    assert!(near(level(&app, -1.75), 51.0 - 0.035), "{:?}", level(&app, -1.75));
    assert_eq!(level(&app, 1.0), None, "nothing left of the lane");

    // The triangle between them, 3.5 x 0.5 / 2, over the 100 of the road.
    let _ = app.run_command_line(&format!("SECTIONVOLUMES ALIGNMENT \"Road\" FROM \"{datum}\" TO \"{top}\" INTERVAL 20 LEFT 5 RIGHT 5 DECIMALS 3 REPORT ONLY"));
    let said: Vec<String> = app.command_line.history.iter().map(|h| h.text.clone()).collect();
    assert!(said.iter().any(|l| l.contains("cut 0.000 m3, fill 87.500 m3")), "{said:#?}");

    app.finish_pending_history(i);
    let steps = app.tabs[i].history.undo_stack.len();
    let doc = &mut app.tabs[i].scene.session.document;
    let view = c3d::add_profile_view(doc, alignment, "View", Vector2::new(1000.0, 500.0), None).unwrap();
    app.tabs[i].scene.bump_geometry();
    app.tabs[i].scene.watch_civil_followers();
    let frame = arch_data(&app, view).profile_view_frame().unwrap();
    let place = |s, z| { let p = frame.to_drawing(s, z); [p.x, p.y, 0.0] };
    run_at(i, &mut app, "EDITPROFILEGEOMETRY", [vec![view], vec![], vec![]], &[place(98.0, 52.2), place(100.0, 56.0)], &[], &[]).unwrap();
    assert!(near(level(&app, -1.75), 53.0 - 0.035), "the surface went up with the road");

    // As surfaces of the drawing every other command reads them.
    app.start_corridor_extract();
    let rows = app.dialogs.surface_dialogs.corridor.as_ref().unwrap().rows.clone();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let _ = app.on_surface_dialog(crate::ui::window::surface_dialogs::SurfaceDialogMsg::CorridorOk);
    let doc = &app.tabs[i].scene.session.document;
    let copies = crate::app::commands::surfaces::surfaces(doc);
    assert_eq!(copies.len(), 2, "{copies:?}");
    let copy = copies.iter().find(|s| s.0 == format!("{top} (1)")).unwrap().1;
    assert!(near(cv::engine_tin(doc, Handle::new(copy)).unwrap().elevations().at(50.0, -1.75), 53.0 - 0.035));
    undo(&mut app);
    undo(&mut app);
    assert!(near(level(&app, -1.75), 51.0 - 0.035));
    assert_eq!(arch_data(&app, profile).profile_pvis()[1].point.y, 52.0);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
}

/// The corridor panels: a region is split and changed, sections are added
/// and removed, the corridor follows, each Apply is one undo step, and a
/// saved drawing gives the definition back.
#[test]
fn the_corridor_panels_change_the_definition_and_build_it_again() {
    use crate::entities::corridor_edit as edit;
    use crate::ui::window::corridor_properties::{CorridorPropertiesMsg as P, Tick};
    use crate::ui::window::corridor_section::CorridorSectionMsg as S;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let line = document::entities::Line::from_points(document::types::Vector3::new(-10.0, -6.0, 0.0), document::types::Vector3::new(110.0, -6.0, 0.0));
    let edge = app.tabs[i].scene.session.document.add_entity(EntityType::Line(line)).unwrap();
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    app.finish_pending_history(i);
    let first = corridor_points(&app, corridor);
    let steps = app.tabs[i].history.undo_stack.len();
    let regions = |app: &OpenCADStudio| {
        let d = edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap();
        d.baselines[0].regions.iter().map(|r| (r.start, r.end, r.frequency.along_tangents, r.targets.len())).collect::<Vec<_>>()
    };

    // Split at the middle; the second half is denser and runs to the line.
    app.tabs[i].scene.select_entity(edge, true);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::CorridorProperties));
    let slot = app.dialogs.corridor_properties_dialog.as_ref().unwrap().shown_slots().iter().position(|s| s.kind == c3d::TargetKind::Offset).unwrap();
    for m in [P::Split, P::Tangents("10".into()), P::Tick(Tick::Profile, true), P::Lines(slot), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error, None);
    assert_eq!(regions(&app), [(0.0, 50.0, 25.0, 0), (50.0, 100.0, 10.0, 1)]);
    let split = corridor_points(&app, corridor);
    let widest = |points: &[[f64; 3]], from: f64, to: f64| points.iter().filter(|p| p[0] > from && p[0] < to).map(|p| -p[1]).fold(0.0, f64::max);
    assert!((widest(&split, 0.0, 49.0) - 3.5).abs() < 1e-6 && (widest(&split, 51.0, 100.0) - 6.0).abs() < 1e-6, "the lane runs to the line in the second half");
    app.close_active_modal();
    undo(&mut app);
    assert_eq!(corridor_points(&app, corridor), first);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
    redo(&mut app);
    assert_eq!(corridor_points(&app, corridor), split);

    // The section panel: the level of the shown points, a section added and
    // taken away.
    let _ = app.run_command_line("VIEWEDITCORRIDORSECTION");
    let sections = |app: &OpenCADStudio| app.dialogs.corridor_section_dialog.as_ref().unwrap().cuts.as_ref().unwrap().cuts.len();
    let before = sections(&app);
    for m in [S::Station("33".into()), S::Add] {
        let _ = app.update_corridor_section(m);
    }
    let state = app.dialogs.corridor_section_dialog.as_ref().unwrap();
    assert_eq!(state.error, None);
    assert_eq!((sections(&app), state.shown().unwrap().station, state.is_added()), (before + 1, 33.0, true));
    // 2 % up from 50, and the lane falls 0.07 over 3.5.
    let levels: Vec<[f64; 2]> = state.shown().unwrap().points.iter().map(|p| p.0).collect();
    assert!((levels[0][1] - 50.66).abs() < 1e-9 && (levels[1][0] - 3.5).abs() < 1e-9 && (levels[1][1] - 50.59).abs() < 1e-9, "{levels:?}");
    let _ = app.update_corridor_section(S::Add);
    assert!(app.dialogs.corridor_section_dialog.as_ref().unwrap().error.is_some(), "it is there already");

    // Written, read and defined the same.
    let doc = &app.tabs[i].scene.session.document;
    let bytes = document::io::dwg::DwgWriter::write_to_vec(doc).unwrap();
    let back = document::Document::from(document::io::dwg::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
    let (ours, theirs) = (edit::definition(doc, corridor).unwrap(), edit::definition(&back, corridor).unwrap());
    assert_eq!(ours, theirs);
    assert_eq!((theirs.baselines[0].regions.len(), theirs.baselines[0].stations.len()), (2, 1));

    let _ = app.update_corridor_section(S::Remove);
    assert_eq!(sections(&app), before);
    // Saved, it opens built, and the panel changes it all the same.
    let built = |app: &OpenCADStudio| {
        let Some(EntityType::Extended(x)) = app.tabs[i].scene.session.document.get_entity(corridor) else { panic!("the corridor is in the drawing") };
        let document::entities::ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
        data.corridor_sections().len()
    };
    assert_eq!(built(&app), 0);
    let doc = &app.tabs[i].scene.session.document;
    let saved = crate::io::prepare_document_for_save(doc.clone(), doc.version);
    let bytes = document::io::dwg::DwgWriter::write_to_vec(&saved).unwrap();
    app.close_active_modal();
    app.tabs[i].scene.session.document = document::Document::from(document::io::dwg::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
    app.tabs[i].scene.bump_geometry();
    assert_eq!(built(&app), before);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().locked, None);
    for m in [P::Tangents("5".into()), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error, None);
    assert_eq!(regions(&app)[0], (0.0, 50.0, 5.0, 0));
    assert!(built(&app) > before, "its record holds the new sections");
    app.close_active_modal();
    // An object that is no corridor has no definition to write.
    assert_eq!(edit::editable(&app.tabs[i].scene.session.document, edge), Err(edit::Refusal::Unread));
}

/// A width target set in the panel to an alignment: the lane runs to it and
/// follows its edits, and undo brings both back. The alignment the corridor
/// runs along is not one to follow.
#[test]
fn a_corridor_follows_the_width_to_an_alignment() {
    use crate::entities::corridor_edit as edit;
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [own, _, corridor] = road(&mut app);
    let ramp = c3d::add_alignment(&mut app.tabs[i].scene.session.document, "Ramp", &[Vector2::new(-10.0, -6.0), Vector2::new(110.0, -6.0)], None).unwrap();
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    app.finish_pending_history(i);
    let first = corridor_points(&app, corridor);
    let edge = |app: &OpenCADStudio, x: f64| {
        let points = corridor_points(app, corridor);
        points.iter().filter(|p| (p[0] - x).abs() < 1e-6).map(|p| -p[1]).fold(0.0, f64::max)
    };
    assert!((edge(&app, 100.0) - 3.5).abs() < 1e-6);

    app.tabs[i].scene.select_entity(own, true);
    app.tabs[i].scene.select_entity(ramp, false);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!((state.lines.len(), state.levels.len()), (2, 0));
    let slot = state.shown_slots().iter().position(|s| s.kind == c3d::TargetKind::Offset).unwrap();
    for m in [P::Lines(slot), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error, None);
    app.close_active_modal();
    let targets = edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap().baselines[0].regions[0].targets.clone();
    assert_eq!(targets.iter().map(|t| t.objects.clone()).collect::<Vec<_>>(), [[ramp.value()]]);
    assert!((edge(&app, 0.0) - 6.0).abs() < 1e-6 && (edge(&app, 100.0) - 6.0).abs() < 1e-6);

    app.tabs[i].scene.watch_civil_followers();
    // Its end moves 6 aside: at 100 the ramp is 5.5 farther.
    run_at(i, &mut app, "EDITALIGNMENTGEOMETRY", [vec![ramp], vec![], vec![]], &[[110.0, -6.0, 0.0], [110.0, -12.0, 0.0]], &[], &[]).unwrap();
    assert!((edge(&app, 0.0) - 6.5).abs() < 1e-6 && (edge(&app, 100.0) - 11.5).abs() < 1e-6, "{} {}", edge(&app, 0.0), edge(&app, 100.0));
    undo(&mut app);
    assert!((edge(&app, 100.0) - 6.0).abs() < 1e-6);
    undo(&mut app);
    assert_eq!(corridor_points(&app, corridor), first);
}

/// A level target set in the panel: the lane's edge takes the level of the
/// feature line, follows it when it is raised, and undo brings both back.
#[test]
fn a_corridor_follows_the_level_of_a_feature_line() {
    use crate::entities::corridor_edit as edit;
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let vertices = |z: f64| [-1.0, 101.0].map(|x| c3d::FeatureLineVertex { point: document::types::Vector3::new(x, -6.0, z), bulge: 0.0, elevation_point: false });
    let doc = &mut app.tabs[i].scene.session.document;
    let site = c3d::add_site(doc, "Kerbs", "").unwrap();
    let kerb = c3d::add_feature_line_vertices(doc, site, "Kerb", &vertices(52.0), None).unwrap();
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    app.finish_pending_history(i);
    let first = corridor_points(&app, corridor);

    app.tabs[i].scene.select_entity(kerb, true);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.levels, [kerb.value()]);
    let slot = state.shown_slots().iter().position(|s| s.kind == c3d::TargetKind::Elevation).unwrap();
    for m in [P::Lines(slot), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error, None);
    app.close_active_modal();
    let target = |app: &OpenCADStudio| edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap().baselines[0].regions[0].targets.clone();
    assert_eq!((target(&app)[0].name.as_str(), target(&app)[0].objects.as_slice()), ("TargetVA", &[kerb.value()][..]));
    let edge = |app: &OpenCADStudio, z: f64| {
        let points = corridor_points(app, corridor);
        let edge: Vec<&[f64; 3]> = points.iter().filter(|p| (p[1] + 3.5).abs() < 1e-6).collect();
        !edge.is_empty() && edge.iter().all(|p| (p[2] - z).abs() < 1e-6)
    };
    assert!(edge(&app, 52.0));

    app.tabs[i].scene.watch_civil_followers();
    app.push_undo_snapshot(i, "RAISE");
    c3d::set_feature_line_vertices(&mut app.tabs[i].scene.session.document, kerb, &vertices(53.0)).unwrap();
    app.tabs[i].scene.bump_geometry();
    assert!(edge(&app, 53.0), "the corridor follows the line");
    undo(&mut app);
    assert!(edge(&app, 52.0));
    undo(&mut app);
    assert_eq!(corridor_points(&app, corridor), first);
}

/// A file opened twice: a rebuild in one is not the other's,
/// and a panel goes on changing the drawing it was opened on.
#[test]
fn a_corridor_panel_and_a_rebuild_keep_to_their_drawing() {
    use crate::entities::corridor_edit as edit;
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, first) = app();
    let [_, _, corridor] = road(&mut app);
    app.tabs.push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let second = app.tabs.len() - 1;
    let bytes = document::io::dwg::DwgWriter::write_to_vec(&app.tabs[first].scene.session.document).unwrap();
    for i in [first, second] {
        let read = document::io::dwg::DwgReader::from_stream(std::io::Cursor::new(bytes.clone())).read().unwrap();
        app.tabs[i].scene.session.document = document::Document::from(read);
    }
    let record = |app: &OpenCADStudio, i: usize| {
        let Some(EntityType::Extended(x)) = app.tabs[i].scene.session.document.get_entity(corridor) else { panic!("the corridor is in the drawing") };
        let document::entities::ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
        data.clone()
    };
    let drawn = |app: &OpenCADStudio, i: usize| crate::entities::corridor::shown(&app.tabs[i].scene.session.document, &record(app, i)).is_some();
    assert_eq!(record(&app, first).raw_dwg_data, record(&app, second).raw_dwg_data);
    for i in [first, second] {
        app.tabs[i].scene.bump_geometry();
    }
    run_at(first, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    assert_eq!((drawn(&app, first), drawn(&app, second)), (true, false));
    let copy = app.tabs[first].scene.session.document.clone();
    assert!(crate::entities::corridor::shown(&copy, &record(&app, first)).is_some(), "a copy to save is the drawing");

    // Every object replaced by an equal one, with no word of which.
    let handles: Vec<Handle> = app.tabs[first].scene.session.document.entities().map(|e| e.common().handle).collect();
    let kept = app.tabs[first].scene.session.document.clone();
    for h in handles {
        let _same = app.tabs[first].scene.session.document.get_entity_mut(h);
    }
    drop(kept);
    app.tabs[first].scene.bump_geometry();
    assert!(drawn(&app, first), "still rebuilt");

    app.active_tab = first;
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    app.active_tab = second;
    for m in [P::Tangents("10".into()), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error, None);
    let spacing = |app: &OpenCADStudio, i: usize| edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap().baselines[0].regions[0].frequency.along_tangents;
    assert_eq!((spacing(&app, first), spacing(&app, second)), (10.0, 25.0));

    // Its drawing closed, it says so and changes nothing.
    app.dialogs.corridor_properties_dialog.as_mut().unwrap().tab = u64::MAX;
    let _ = app.update_corridor_properties(P::Apply);
    assert!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error.is_some());
    assert_eq!((spacing(&app, first), spacing(&app, second)), (10.0, 25.0));
}

/// A definition the record's writer refuses changes nothing and leaves no
/// undo step.
#[test]
fn a_refused_corridor_definition_leaves_no_undo_step() {
    use crate::entities::corridor_edit as edit;
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    app.tabs[i].scene.bump_geometry();
    app.finish_pending_history(i);
    let steps = app.tabs[i].history.undo_stack.len();
    let was = app.tabs[i].scene.session.document.clone();
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    // An assembly the drawing does not have.
    app.dialogs.corridor_properties_dialog.as_mut().unwrap().now.baselines[0].regions[0].assembly = 0xFFFF_FFF0;
    let _ = app.update_corridor_properties(P::Apply);
    assert!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().error.is_some());
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps);
    assert!(app.tabs[i].scene.session.document == was);
    assert!(edit::change(&was, corridor, &edit::definition(&was, corridor).unwrap(), None).is_ok());
}

/// The picture other programs draw a profile view and an alignment from
/// follows an edit; an object without one gets none.
#[test]
fn a_geometry_edit_draws_the_saved_pictures_again() {
    use crate::entities::proxy_graphics::{decode, encode};
    let (mut app, i) = app();
    let [alignment, profile, _] = road(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let view = c3d::add_profile_view(doc, alignment, "View", Vector2::new(1000.0, 500.0), None).unwrap();
    let live = |app: &OpenCADStudio, h: Handle| cv::decoded(arch_data(app, h), h.value(), &app.tabs[i].scene.session.document).unwrap();
    for h in [view, alignment] {
        let blob = encode(&live(&app, h)).unwrap();
        app.tabs[i].scene.session.document.get_entity_mut(h).unwrap().common_mut().graphic_data = Some(blob);
    }
    app.tabs[i].scene.bump_geometry();
    let picture = |app: &OpenCADStudio, h: Handle| app.tabs[i].scene.session.document.get_entity(h).unwrap().common().graphic_data.clone();
    let runs = |d: &crate::entities::proxy_graphics::Decoded| {
        let mut runs: Vec<_> = d.polylines.iter().map(|p| p.points.to_vec()).collect();
        runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        runs
    };
    let (of_view, of_road) = (picture(&app, view), picture(&app, alignment));

    let frame = arch_data(&app, view).profile_view_frame().unwrap();
    let place = |s, z| { let p = frame.to_drawing(s, z); [p.x, p.y, 0.0] };
    run_at(i, &mut app, "EDITPROFILEGEOMETRY", [vec![view], vec![], vec![]], &[place(98.0, 52.2), place(100.0, 51.0)], &[], &[]).unwrap();
    let now = picture(&app, view);
    assert_ne!(now, of_view);
    let (saved, drawn) = (decode(&now.unwrap()), live(&app, view));
    assert_eq!(runs(&saved), runs(&drawn));
    assert_eq!(saved.texts.len(), drawn.texts.len());
    assert_eq!(picture(&app, alignment), of_road, "the alignment did not move");
    assert_eq!(picture(&app, profile), None);

    run_at(i, &mut app, "EDITALIGNMENTGEOMETRY", [vec![alignment], vec![], vec![]], &[[1.0, 1.0, 0.0], [0.0, 30.0, 0.0]], &[], &[]).unwrap();
    assert_ne!(picture(&app, alignment), of_road);
    assert_eq!(runs(&decode(&picture(&app, alignment).unwrap())), runs(&live(&app, alignment)));
    undo(&mut app);
    undo(&mut app);
    assert_eq!((picture(&app, view), picture(&app, alignment)), (of_view, of_road));
}

/// Crossfall from two strings in Corridor Properties: the strip's two
/// strings are picked in the drawing, Apply builds the corridor with their
/// slope, the section panel marks it, and one undo takes it all back. The
/// road rises 2 % from 50; string A is 2 right of it 0.10 above the road,
/// string B 6 right 0.06 above: A to B falls 0.04 over 4, 1 % outwards,
/// so the lane's edge 3.5 out is 0.035 below the road in place of 0.07.
#[test]
fn a_strip_takes_its_crossfall_from_two_strings_picked_in_the_panel() {
    use crate::entities::corridor_crossfall as crossfall;
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let string = |app: &mut OpenCADStudio, y: f64, above: f64| {
        let points = [-1.0, 101.0].map(|x: f64| document::types::Vector3::new(x, y, 50.0 + 0.02 * x + above)).to_vec();
        app.tabs[i].scene.session.document.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points)))).unwrap()
    };
    let (a, b) = (string(&mut app, -2.0, 0.10), string(&mut app, -6.0, 0.06));
    let flat = document::entities::Line::from_points(document::types::Vector3::new(0.0, -8.0, 0.0), document::types::Vector3::new(100.0, -8.0, 0.0));
    let flat = app.tabs[i].scene.session.document.add_entity(EntityType::Line(flat)).unwrap();
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    app.finish_pending_history(i);
    let first = corridor_points(&app, corridor);
    let steps = app.tabs[i].history.undo_stack.len();
    // The lane's outer edge: the points 3.5 right of the road.
    let edge = |points: &[[f64; 3]]| points.iter().filter(|p| (p[1] + 3.5).abs() < 1e-6).map(|p| p[2] - (50.0 + 0.02 * p[0])).collect::<Vec<_>>();
    assert!(!edge(&first).is_empty() && edge(&first).iter().all(|d| (d + 0.07).abs() < 1e-6));

    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert!(!state.changed(), "nothing to apply yet");
    let strip = state.strips()[0].subassembly;
    let pick = |app: &mut OpenCADStudio, which: usize, line: Handle| {
        let _ = app.update_corridor_properties(P::CrossfallPick(strip, which));
        assert_eq!(app.active_modal, None, "the panel steps aside");
        let _ = app.dispatch_command(&format!("{} {:X}", crate::modules::civil::corridor_string_pick::STRING_PICKED, line.value()));
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::CorridorProperties), "and comes back");
    };
    // A line without levels is refused, with words.
    pick(&mut app, 0, flat);
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert!(state.error.as_deref().is_some_and(|e| e.contains("no levels")) && state.rules.is_empty());
    pick(&mut app, 0, b);
    pick(&mut app, 1, a);
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.start_slopes.get(&strip).map(String::as_str), Some("At the region's start the strings give -1.00 %."));
    let _ = app.update_corridor_properties(P::Apply);
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.error, None);
    assert!(!state.changed(), "the panel opens again on what was written");
    let doc = &app.tabs[i].scene.session.document;
    assert_eq!(crossfall::of_handle(doc, corridor.value()).iter().map(|c| c.lines).collect::<Vec<_>>(), [[b.value(), a.value()]]);
    let carried = corridor_points(&app, corridor);
    assert!(edge(&carried).len() == edge(&first).len() && edge(&carried).iter().all(|d| (d + 0.035).abs() < 1e-6), "{:?}", edge(&carried));
    app.close_active_modal();

    // The section panel marks the strings and the slope.
    let _ = app.run_command_line("VIEWEDITCORRIDORSECTION");
    let cut = app.dialogs.corridor_section_dialog.as_ref().unwrap().shown().unwrap().clone();
    let mark = &cut.strings[0];
    let road_at = 50.0 + 0.02 * cut.station;
    assert_eq!(mark.slope.map(|s| (s * 1e6).round() / 1e6), Some(-0.01));
    let [Some(on_b), Some(on_a)] = mark.crossings else { panic!("both cross: {mark:?}") };
    assert!((on_a[0] - 2.0).abs() < 1e-6 && (on_a[1] - road_at - 0.10).abs() < 1e-6 && (on_b[0] - 6.0).abs() < 1e-6, "{mark:?}");
    app.close_active_modal();

    // One undo step takes the rule and the levels back.
    undo(&mut app);
    assert!(crossfall::of_handle(&app.tabs[i].scene.session.document, corridor.value()).is_empty());
    assert_eq!(corridor_points(&app, corridor), first);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
    redo(&mut app);
    assert_eq!(corridor_points(&app, corridor), carried);
}

/// A width target erased and drawn again, as an import that replaces a line
/// does: the corridor keeps its shape and says the line is gone; the panel
/// offers the new line by the same string name and puts it in only when it
/// is ticked, in one undo step. A move keeps the handle: nothing is gone.
#[test]
fn a_line_erased_and_drawn_again_is_offered_in_the_panel_and_put_in_when_ticked() {
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let named = |app: &mut OpenCADStudio, y: f64, name: &str| {
        let points = [-1.0, 101.0].map(|x: f64| document::types::Vector3::new(x, y, 50.0 + 0.02 * x)).to_vec();
        let doc = &mut app.tabs[i].scene.session.document;
        let h = doc.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points)))).unwrap();
        crate::entities::dispatch::set_entity_xdata(doc, h, "StringName", Some(vec![document::xdata::XDataValue::String(name.into())]));
        app.tabs[i].scene.bump_geometry();
        h
    };
    let edge = named(&mut app, -6.0, "EDGE-1");
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
    app.tabs[i].scene.select_entity(edge, true);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let slot = app.dialogs.corridor_properties_dialog.as_ref().unwrap().shown_slots().iter().position(|s| s.kind == c3d::TargetKind::Offset).unwrap();
    for m in [P::Lines(slot), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    assert!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().gone.is_empty());
    app.close_active_modal();
    app.finish_pending_history(i);
    let widest = |app: &OpenCADStudio| corridor_points(app, corridor).iter().map(|p| -p[1]).fold(0.0, f64::max);
    let target = |app: &OpenCADStudio| crate::entities::corridor_edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap().baselines[0].regions[0].targets[0].objects.clone();
    assert!((widest(&app) - 6.0).abs() < 1e-6);

    // Typed as the user types: the notices of an edit are said once the
    // message is handled.
    let typed = |app: &mut OpenCADStudio, words: &str| {
        let _ = app.update(crate::app::Message::CommandInput(words.to_string()));
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    };
    // A move keeps the handle: the corridor follows, nothing is gone.
    app.tabs[i].scene.select_entity(edge, true);
    for words in ["MOVE", "0,0", "0,-0.5"] {
        typed(&mut app, words);
    }
    app.finish_pending_history(i);
    assert!(app.tabs[i].scene.session.document.get_entity(edge).is_some());
    assert!((widest(&app) - 6.5).abs() < 1e-6, "{}", widest(&app));
    assert!(crate::entities::corridor_gone::gone(&app.tabs[i].scene.session.document, corridor).is_empty());

    // Erased: it keeps its shape and says so.
    let said_before = app.command_line.history.len();
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(edge, true);
    typed(&mut app, "ERASE");
    app.finish_pending_history(i);
    assert!(app.tabs[i].scene.session.document.get_entity(edge).is_none());
    assert!((widest(&app) - 6.5).abs() < 1e-6, "the last shape is kept: {}", widest(&app));
    let said: Vec<String> = app.command_line.history[said_before..].iter().map(|h| h.text.clone()).collect();
    assert!(said.iter().any(|l| l.contains("Corridor") && l.contains("EDGE-1") && l.contains("is gone")), "{said:#?}");

    // Drawn again by the same string name: offered, not put in.
    let new = named(&mut app, -7.0, "EDGE-1");
    app.finish_pending_history(i);
    let steps = app.tabs[i].history.undo_stack.len();
    assert_eq!(target(&app), [edge.value()]);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.gone.len(), 1);
    let row = &state.gone[0];
    assert!(row.name.contains("EDGE-1") && row.place.contains("Region") && row.place.contains("width"), "{row:?}");
    assert_eq!((row.candidates.iter().map(|c| c.0).collect::<Vec<_>>(), row.chosen, row.used), (vec![new.value()], Some(new.value()), false));
    assert!(row.candidates[0].1.contains("102.000"), "its length: {:?}", row.candidates[0].1);
    assert!(!state.changed(), "nothing is put in by itself");
    let _ = app.update_corridor_properties(P::GoneUse(edge.value(), true));
    assert!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().changed());
    let _ = app.update_corridor_properties(P::GoneUse(edge.value(), false));
    assert!(!app.dialogs.corridor_properties_dialog.as_ref().unwrap().changed(), "untick takes it back");
    for m in [P::GoneUse(edge.value(), true), P::Apply] {
        let _ = app.update_corridor_properties(m);
    }
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.error, None);
    assert!(state.gone.is_empty() && !state.changed());
    app.close_active_modal();
    app.finish_pending_history(i);
    assert_eq!(target(&app), [new.value()]);
    assert!((widest(&app) - 7.0).abs() < 1e-6, "{}", widest(&app));

    // One undo step puts the gone one back in the definition.
    undo(&mut app);
    assert_eq!(target(&app), [edge.value()]);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps, "one step");
}

/// A target set elsewhere has no name on the corridor. Erased in this
/// session, it is still named by what the line was known by, and a line
/// drawn again by the same string name is offered in the panel.
#[test]
fn a_line_set_elsewhere_and_erased_here_is_named_and_offered() {
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let points = [-1.0, 101.0].map(|x: f64| document::types::Vector3::new(x, -6.0, 50.0 + 0.02 * x)).to_vec();
    let doc = &mut app.tabs[i].scene.session.document;
    let edge = doc.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points.clone())))).unwrap();
    crate::entities::dispatch::set_entity_xdata(doc, edge, "StringName", Some(vec![document::xdata::XDataValue::String("EDGE-1".into())]));
    let part = crate::entities::corridor_edit::target_slots(doc, crate::entities::corridor_edit::definition(doc, corridor).unwrap().baselines[0].regions[0].assembly)
        .into_iter()
        .find(|s| s.kind == c3d::TargetKind::Offset)
        .unwrap();
    let mut definition = crate::entities::corridor_edit::definition(doc, corridor).unwrap().as_ref().clone();
    definition.baselines[0].regions[0].targets.push(c3d::RegionTarget { subassembly: part.subassembly, name: part.name, kind: c3d::TargetKind::Offset, objects: vec![edge.value()], farthest: false });
    c3d::set_corridor_definition(doc, corridor, &definition).unwrap();
    assert!(crate::entities::corridor_crossfall::names_of_handle(doc, corridor.value()).is_empty(), "no names kept");
    app.tabs[i].scene.bump_geometry();
    run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();

    let typed = |app: &mut OpenCADStudio, words: &str| {
        let _ = app.update(crate::app::Message::CommandInput(words.to_string()));
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    };
    let said_before = app.command_line.history.len();
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(edge, true);
    typed(&mut app, "ERASE");
    app.finish_pending_history(i);
    let said: Vec<String> = app.command_line.history[said_before..].iter().map(|h| h.text.clone()).collect();
    assert!(said.iter().any(|l| l.contains("EDGE-1") && l.contains("is gone")), "{said:#?}");
    // REBUILDCORRIDOR names it the same way.
    let rebuilt = run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]);
    let rebuilt = rebuilt.unwrap_or_else(|e| e);
    assert!(rebuilt.contains("EDGE-1") && rebuilt.contains("is gone"), "{rebuilt}");

    let doc = &mut app.tabs[i].scene.session.document;
    let moved: Vec<_> = points.iter().map(|p| document::types::Vector3::new(p.x, -7.0, p.z)).collect();
    let new = doc.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(moved)))).unwrap();
    crate::entities::dispatch::set_entity_xdata(doc, new, "StringName", Some(vec![document::xdata::XDataValue::String("EDGE-1".into())]));
    app.tabs[i].scene.bump_geometry();
    app.finish_pending_history(i);
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.gone.len(), 1);
    assert!(state.gone[0].name.contains("EDGE-1"), "{:?}", state.gone[0]);
    assert_eq!(state.gone[0].chosen, Some(new.value()));
}

/// A string of a crossfall rule that is gone is shown in the panel by the
/// name kept of it, not by its handle.
#[test]
fn a_gone_crossfall_string_is_shown_by_its_name() {
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let mut string = |y: f64, name: &str| {
        let points = [-1.0, 101.0].map(|x: f64| document::types::Vector3::new(x, y, 50.0 + 0.02 * x)).to_vec();
        let h = doc.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points)))).unwrap();
        crate::entities::dispatch::set_entity_xdata(doc, h, "StringName", Some(vec![document::xdata::XDataValue::String(name.into())]));
        h
    };
    let (a, b) = (string(-2.0, "STRING-A"), string(-6.0, "STRING-B"));
    let part = crate::entities::corridor_edit::target_slots(doc, crate::entities::corridor_edit::definition(doc, corridor).unwrap().baselines[0].regions[0].assembly)[0].subassembly;
    let rule = crate::entities::corridor_crossfall::Crossfall { baseline: 0, region: 0, subassembly: part, lines: [a.value(), b.value()] };
    crate::entities::corridor_crossfall::set(doc, corridor, &[rule]).unwrap();
    doc.remove_entity(a);
    app.tabs[i].scene.bump_geometry();
    let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
    let state = app.dialogs.corridor_properties_dialog.as_ref().unwrap();
    assert_eq!(state.string_names.get(&a.value()).map(String::as_str), Some("STRING-A"));
    let said = state.start_slopes.get(&part).cloned().unwrap_or_default();
    assert!(said.contains("STRING-A"), "{said}");
}

/// With two lines gone, the panel lists both above the region; Apply is
/// still in reach on a small screen and puts in both ticked.
#[test]
fn two_gone_lines_leave_apply_in_reach_on_a_small_screen() {
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    for (width, height) in [(1366.0, 768.0), (1920.0, 1080.0)] {
        let (mut app, i) = app();
        let [_, _, corridor] = road(&mut app);
        let named = |app: &mut OpenCADStudio, y: f64, name: &str| {
            let points = [-1.0, 101.0].map(|x: f64| document::types::Vector3::new(x, y, 50.0 + 0.02 * x)).to_vec();
            let doc = &mut app.tabs[i].scene.session.document;
            let h = doc.add_entity(EntityType::Polyline3D(Box::new(document::entities::Polyline3D::from_points(points)))).unwrap();
            crate::entities::dispatch::set_entity_xdata(doc, h, "StringName", Some(vec![document::xdata::XDataValue::String(name.into())]));
            app.tabs[i].scene.bump_geometry();
            h
        };
        let (edge, level) = (named(&mut app, -6.0, "EDGE-1"), named(&mut app, -6.0, "LEVEL-1"));
        run_at(i, &mut app, "REBUILDCORRIDOR", Default::default(), &[], &[], &[]).unwrap();
        for (line, kind) in [(edge, c3d::TargetKind::Offset), (level, c3d::TargetKind::Elevation)] {
            app.tabs[i].scene.session.deselect_all();
            app.tabs[i].scene.select_entity(line, true);
            let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
            let slot = app.dialogs.corridor_properties_dialog.as_ref().unwrap().shown_slots().iter().position(|s| s.kind == kind).unwrap();
            for m in [P::Lines(slot), P::Apply] {
                let _ = app.update_corridor_properties(m);
            }
            app.close_active_modal();
            app.finish_pending_history(i);
        }
        let objects = |app: &OpenCADStudio| {
            let d = crate::entities::corridor_edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap();
            d.baselines[0].regions[0].targets.iter().flat_map(|t| t.objects.clone()).collect::<Vec<_>>()
        };
        assert_eq!(objects(&app), [edge.value(), level.value()]);
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(edge, true);
        app.tabs[i].scene.select_entity(level, false);
        let _ = app.update(crate::app::Message::CommandInput("ERASE".into()));
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        app.finish_pending_history(i);
        let (edge2, level2) = (named(&mut app, -7.0, "EDGE-1"), named(&mut app, -7.0, "LEVEL-1"));
        app.finish_pending_history(i);
        let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
        let gone: Vec<u64> = app.dialogs.corridor_properties_dialog.as_ref().unwrap().gone.iter().map(|g| g.handle).collect();
        assert_eq!(gone.len(), 2, "{width} x {height}");
        for g in gone {
            let _ = app.update_corridor_properties(P::GoneUse(g, true));
        }
        apply_in_reach(&mut app, width, height);
        assert_eq!(objects(&app), [edge2.value(), level2.value()], "both put in at {width} x {height}");
    }
}

/// Clicks Apply of the open Corridor Properties in the whole window at
/// `width` x `height`: it is inside the window, and the click reaches it.
pub(crate) fn apply_in_reach(app: &mut OpenCADStudio, width: f32, height: f32) {
    let messages: Vec<crate::app::Message> = {
        let _one = crate::headless_ui_lock();
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), iced::Size::new(width, height), app.view_main());
        let apply = ui.find("Apply").expect("Apply is shown").bounds();
        assert!(apply.y >= 0.0 && apply.y + apply.height <= height, "Apply at {apply:?} in a window {width} x {height}");
        ui.click("Apply").expect("Apply takes the click");
        ui.into_messages().collect()
    };
    assert!(!messages.is_empty(), "the click did something");
    for m in messages {
        let _ = app.update(m);
    }
}

/// Corridor Properties scrolls between the corridor list and its buttons: on
/// a small screen, with an assembly of three strips, Apply is still in reach
/// and applies.
#[test]
fn corridor_properties_keeps_apply_in_reach_on_a_small_screen() {
    use c3d::pkt::{chain, new_part_name, parameter_side, point_delta, PktPackage, PktSide};
    use crate::ui::window::corridor_properties::CorridorPropertiesMsg as P;
    let (mut app, i) = app();
    let [_, _, corridor] = road(&mut app);
    let doc = &mut app.tabs[i].scene.session.document;
    let assembly = crate::entities::corridor_edit::definition(doc, corridor).unwrap().baselines[0].regions[0].assembly;
    let mut strip = PktPackage::new_package("Strip", &new_part_name("Strip"));
    strip.parameters = vec![parameter_side(PktSide::Right)];
    (strip.flowchart, strip.start) = chain(vec![
        point_delta(1, "P1", None, None, "0", "0", &[]),
        point_delta(2, "P2", Some("P1"), Some(("L1", &["Top"])), "3.5", "-0.07", &["ETW"]),
    ]);
    let source = c3d::PktSource { library: "[ \"C:\\\\Strip.pkt\" ]".into(), path: "C:\\Strip.pkt".into() };
    for name in ["Lane 2", "Lane 3"] {
        c3d::add_pkt_subassembly(doc, Handle::new(assembly), name, &source, &strip, PktSide::Left, &[], None).unwrap();
    }
    app.tabs[i].scene.bump_geometry();
    for (width, height, name) in [(1366.0, 768.0, "Small"), (1920.0, 1080.0, "Large")] {
        let _ = app.run_command_line("EDITCORRIDORPROPERTIES");
        assert_eq!(app.dialogs.corridor_properties_dialog.as_ref().unwrap().strips().len(), 3);
        let _ = app.update_corridor_properties(P::Name(name.into()));
        apply_in_reach(&mut app, width, height);
        let now = crate::entities::corridor_edit::definition(&app.tabs[i].scene.session.document, corridor).unwrap();
        assert_eq!(now.baselines[0].regions[0].name, name, "applied at {width} x {height}");
    }
}

/// A DXF keeps civil records as proxies: opened again, the alignment in it is
/// an alignment and another one can be made (#6068). A drawing in a format
/// before 2007 is refused with words that say what to do.
#[test]
fn an_alignment_is_made_in_a_drawing_from_a_dxf() {
    let (mut app, i) = app();
    let points = [([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([200.0, 50.0], 0.0)];
    let line = polyline(&mut app, &points, false);
    create(&mut app, line, 0.0).unwrap();
    let before = alignments(&app);
    let dxf = document::DxfWriter::new(&app.tabs[i].scene.session.document).write_to_vec().unwrap();
    app.tabs[i].scene.session.document = crate::io::load_bytes("road.dxf", dxf).unwrap();
    assert_eq!(alignments(&app), before);
    let line = polyline(&mut app, &points, false);
    create(&mut app, line, 0.0).unwrap();
    assert_eq!(alignments(&app).len(), 2);

    let (mut app, i) = self::app();
    app.tabs[i].scene.session.document.version = document::types::DxfVersion::AC1018;
    let line = polyline(&mut app, &points, false);
    let told = create(&mut app, line, 0.0).unwrap_err();
    assert!(told.contains("DWG 2018"), "{told}");
}

/// An alignment is made again after the first one was undone, and in a
/// drawing that came back from a DXF or DWG file with one.
#[test]
fn an_alignment_is_made_in_a_drawing_that_had_one() {
    let line = [([0.0, 0.0], 0.0), ([100.0, 0.0], 0.0), ([100.0, 100.0], 0.0)];
    let (mut app, _) = app();
    let handle = polyline(&mut app, &line, false);
    create(&mut app, handle, 0.0).expect("the first");
    let _ = app.update(crate::app::Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(alignments(&app).is_empty(), "undone");
    create(&mut app, handle, 0.0).expect("after undo");

    let dir = std::env::temp_dir().join(format!("ocs_alignment_again_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failed = Vec::new();
    for name in ["2018.dwg", "2013.dwg", "2010.dwg", "2004.dwg", "2000.dwg", "2018.dxf", "2010.dxf"] {
        let path = dir.join(name);
        let version = name.split('.').next().unwrap();
        let _ = app.run_command_line(&format!("SAVEAS {version} \"{}\"", path.display()));
        let doc = match crate::io::load_file(&path) {
            Ok(doc) => doc,
            Err(e) => {
                failed.push(format!("{name}: load {e}"));
                continue;
            }
        };
        let (mut again, i) = self::app();
        again.tabs[i].scene.session.document = doc;
        let handle = polyline(&mut again, &line, false);
        // A format without a place for civil texts, and a DXF that holds the
        // records of a newer one, say what to save the drawing as.
        let refused = matches!(name, "2004.dwg" | "2000.dwg" | "2010.dxf");
        match create(&mut again, handle, 0.0) {
            Err(e) if refused && e.contains("DWG 2018") => {}
            Ok(_) if !refused => {}
            other => failed.push(format!("{name}: {other:?}")),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The ground of the surface profile tests: a plane.
fn plane(x: f64, y: f64) -> f64 {
    100.0 + 0.1 * x + 0.05 * y
}

/// An alignment through local `points` with their bulges.
fn alignment_through(app: &mut OpenCADStudio, points: &[([f64; 2], f64)]) -> Handle {
    let points: Vec<_> = points.iter().map(|&([x, y], bulge)| ([500_000.0 + x, 6_000_000.0 + y], bulge)).collect();
    let line = polyline(app, &points, false);
    create(app, line, 0.0).expect("the alignment is created");
    *civil_of(app, "AECC_ALIGNMENT").last().unwrap()
}

/// CREATESURFACEPROFILE: the profile it makes.
fn surface_profile(app: &mut OpenCADStudio, alignment: Handle, surface: Handle, offset: f64) -> Handle {
    run(app, "CREATESURFACEPROFILE", [vec![alignment], vec![surface], Vec::new()], &[], &[("offset", offset)], &[]).expect("the surface profile is created");
    *civil_of(app, "AECC_PROFILE").last().unwrap()
}

fn profile_view(app: &mut OpenCADStudio, alignment: Handle) -> Handle {
    run(app, "CREATEPROFILEVIEW", [vec![alignment], Vec::new(), Vec::new()], &[[500_000.0, 6_000_500.0, 0.0]], &[], &[]).expect("the profile view is created");
    *civil_of(app, "AECC_PROFILE_VIEW").last().unwrap()
}

/// The ground lines the view `view` draws, as station and elevation: its
/// lines that are not a straight one of its axes and grid.
fn drawn_ground(doc: &document::Document, view: Handle) -> Vec<Vec<[f64; 2]>> {
    let data = cv::civil_data(doc.get_entity(view).unwrap()).unwrap();
    let frame = data.profile_view_frame().unwrap();
    let drawn = cv::decoded(data, view.value(), doc).unwrap();
    let lines = drawn.polylines.iter().map(|p| {
        let at = |q: &[f64; 3]| [frame.station_min + q[0] - frame.origin.x, frame.elevation_min + (q[1] - frame.origin.y) / frame.vertical_scale];
        p.points.iter().map(at).collect::<Vec<_>>()
    });
    lines.filter(|l| l.len() >= 2 && l.iter().any(|p| (p[0] - l[0][0]).abs() > 1e-3) && l.iter().any(|p| (p[1] - l[0][1]).abs() > 1e-3)).collect()
}

/// `run` goes from station `from` to `to`, `z(station)` high all along.
fn follows_ground(run: &[[f64; 2]], from: f64, to: f64, z: impl Fn(f64) -> f64) {
    let (first, last) = (run[0], run[run.len() - 1]);
    assert!((first[0] - from).abs() < 1e-3 && (last[0] - to).abs() < 1e-3, "{first:?} to {last:?}, not {from} to {to}");
    assert!(run.windows(2).all(|w| w[1][0] >= w[0][0]), "{run:?}");
    for p in run {
        assert!((p[1] - z(p[0])).abs() < 1e-3, "{p:?}, not {}", z(p[0]));
    }
}

/// `record`'s object put in the place of `at`, as an edit leaves it, and
/// what is drawn again for it.
fn replace_record(app: &mut OpenCADStudio, at: Handle, record: Handle) -> Vec<Handle> {
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.watch_civil_followers();
    let doc = &mut scene.session.document;
    let mut edited = doc.get_entity(record).unwrap().clone();
    doc.remove_entity(record);
    edited.common_mut().handle = at;
    *doc.get_entity_mut(at).unwrap() = edited;
    let redrawn = scene.refresh_civil_followers(&[(at, crate::scene::ChangeKind::Modified)]);
    redrawn.into_iter().map(|(h, _)| h).collect()
}

#[test]
fn a_surface_profile_is_drawn_along_a_straight_alignment_at_its_offset() {
    let (mut app, i) = app();
    let surface = grid_surface(&mut app, "Ground", 10, plane);
    let alignment = alignment_through(&mut app, &[([10.0, 50.0], 0.0), ([90.0, 50.0], 0.0)]);
    for (n, offset) in [0.0, 5.0, -8.0].into_iter().enumerate() {
        surface_profile(&mut app, alignment, surface, offset);
        let view = profile_view(&mut app, alignment);
        let ground = drawn_ground(&app.tabs[i].scene.session.document, view);
        assert_eq!(ground.len(), n + 1, "a line for each profile");
        // East-bound: the right is south.
        assert!(ground.iter().any(|run| (run[0][1] - plane(10.0, 50.0 - offset)).abs() < 1e-6), "offset {offset}: {ground:?}");
        for run in &ground {
            follows_ground(run, 0.0, 80.0, |s| run[0][1] + 0.1 * s);
        }
    }
}

#[test]
fn a_surface_profile_is_drawn_around_a_curve_at_its_offset() {
    // 30 m east, then a left quarter of radius 30 about (40, 80).
    let arc = std::f64::consts::FRAC_PI_2 * 30.0;
    for offset in [0.0, 6.0, -6.0] {
        let (mut app, i) = app();
        let surface = grid_surface(&mut app, "Ground", 10, plane);
        let alignment = alignment_through(&mut app, &[([10.0, 50.0], 0.0), ([40.0, 50.0], (std::f64::consts::PI / 8.0).tan()), ([70.0, 80.0], 0.0)]);
        surface_profile(&mut app, alignment, surface, offset);
        let view = profile_view(&mut app, alignment);
        let ground = drawn_ground(&app.tabs[i].scene.session.document, view);
        assert_eq!(ground.len(), 1, "{ground:?}");
        assert!(ground[0].len() > 60, "the curve is followed: {} points", ground[0].len());
        follows_ground(&ground[0], 0.0, 30.0 + arc, |s| {
            if s <= 30.0 {
                return plane(10.0 + s, 50.0 - offset);
            }
            let (turned, radius) = ((s - 30.0) / 30.0, 30.0 + offset);
            plane(40.0 + radius * turned.sin(), 80.0 - radius * turned.cos())
        });
    }
}

#[test]
fn a_surface_profile_is_open_where_the_surface_is_missing() {
    let (mut app, i) = app();
    // No ground from x = 30 to 50, and the alignment runs on past its end.
    let surface = holed_surface(&mut app, "Ground", 10, plane, |i, _| !(3..5).contains(&i));
    let alignment = alignment_through(&mut app, &[([10.0, 45.0], 0.0), ([120.0, 45.0], 0.0)]);
    let profile = surface_profile(&mut app, alignment, surface, 3.0);
    let view = profile_view(&mut app, alignment);
    let doc = &app.tabs[i].scene.session.document;
    let ground = drawn_ground(doc, view);
    assert_eq!(ground.len(), 2, "{ground:?}");
    follows_ground(&ground[0], 0.0, 20.0, |s| plane(10.0 + s, 42.0));
    follows_ground(&ground[1], 40.0, 90.0, |s| plane(10.0 + s, 42.0));
    // The record holds sampled elevations only, none across the gap.
    let held = arch_data(&app, profile).profile_surface_chain();
    assert!((held[0].point.x - 40.0).abs() < 1e-6 && (held[held.len() - 1].point.x - 90.0).abs() < 1e-6, "{held:?}");
    assert!(held.iter().all(|p| (p.point.y - plane(10.0 + p.point.x, 42.0)).abs() < 1e-6), "{held:?}");
    // The view has room for all of the ground drawn.
    let frame = arch_data(&app, view).profile_view_frame().unwrap();
    assert!(ground.iter().flatten().all(|p| (frame.elevation_min..=frame.elevation_max).contains(&p[1])));
}

#[test]
fn a_surface_profile_follows_its_surface_and_alignment_also_after_reopening() {
    for offset in [0.0, 5.0] {
        let (mut app, i) = app();
        let surface = grid_surface(&mut app, "Ground", 10, plane);
        let alignment = alignment_through(&mut app, &[([10.0, 50.0], 0.0), ([90.0, 50.0], 0.0)]);
        surface_profile(&mut app, alignment, surface, offset);
        let view = profile_view(&mut app, alignment);

        // The ground is raised by 2, then the alignment moved 20 north.
        let raised = grid_surface(&mut app, "Raised", 7, |x, y| plane(x, y) + 2.0);
        assert!(replace_record(&mut app, surface, raised).contains(&view), "the view is drawn again");
        let ground = drawn_ground(&app.tabs[i].scene.session.document, view);
        assert_eq!(ground.len(), 1);
        follows_ground(&ground[0], 0.0, 80.0, |s| plane(10.0 + s, 50.0 - offset) + 2.0);
        let moved = alignment_through(&mut app, &[([10.0, 70.0], 0.0), ([80.0, 70.0], 0.0)]);
        assert!(replace_record(&mut app, alignment, moved).contains(&view), "the view is drawn again");
        let now = |s: f64| plane(10.0 + s, 70.0 - offset) + 2.0;
        follows_ground(&drawn_ground(&app.tabs[i].scene.session.document, view)[0], 0.0, 70.0, now);

        let doc = &app.tabs[i].scene.session.document;
        let saved = crate::io::prepare_document_for_save(doc.clone(), doc.version);
        let bytes = document::io::dwg::DwgWriter::write_to_vec(&saved).unwrap();
        let back = document::Document::from(document::io::dwg::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
        let ground = drawn_ground(&back, view);
        assert_eq!(ground.len(), 1, "offset {offset}");
        follows_ground(&ground[0], 0.0, 70.0, now);
    }
}

/// A profile another program sampled can be one it keeps as it was.
#[test]
fn a_profile_ocs_did_not_sample_shows_the_elevations_it_holds() {
    let (mut app, i) = app();
    let surface = grid_surface(&mut app, "Ground", 10, plane);
    let alignment = alignment_through(&mut app, &[([10.0, 50.0], 0.0), ([90.0, 50.0], 0.0)]);
    let held = [Vector2::new(0.0, 90.0), Vector2::new(80.0, 95.0)];
    let doc = &mut app.tabs[i].scene.session.document;
    c3d::add_surface_profile_with_chain(doc, alignment, surface, "As built", 0.0, None, &held, None).unwrap();
    let view = profile_view(&mut app, alignment);
    let ground = drawn_ground(&app.tabs[i].scene.session.document, view);
    assert_eq!(ground.len(), 1, "{ground:?}");
    follows_ground(&ground[0], 0.0, 80.0, |s| 90.0 + s / 16.0);
}

/// At a corner without a curve the line at an offset jumps: the ground
/// steps there, and stays one line.
#[test]
fn a_surface_profile_steps_at_a_corner_of_the_alignment() {
    let (mut app, i) = app();
    let surface = grid_surface(&mut app, "Ground", 10, plane);
    let alignment = alignment_through(&mut app, &[([10.0, 50.0], 0.0), ([50.0, 50.0], 0.0), ([50.0, 90.0], 0.0)]);
    let profile = surface_profile(&mut app, alignment, surface, 4.0);
    let view = profile_view(&mut app, alignment);
    let ground = drawn_ground(&app.tabs[i].scene.session.document, view);
    assert_eq!(ground.len(), 1, "{ground:?}");
    // East at y = 46, then north at x = 54.
    let corner = ground[0].windows(2).position(|w| (w[1][0] - w[0][0]).abs() < 1e-6 && (w[1][1] - w[0][1]).abs() > 0.1).expect("a step");
    follows_ground(&ground[0][..=corner], 0.0, 40.0, |s| plane(10.0 + s, 46.0));
    follows_ground(&ground[0][corner + 1..], 40.0, 80.0, |s| plane(54.0, 10.0 + s));
    // What the record holds steps too.
    assert_eq!(arch_data(&app, profile).profile_surface_chain().len(), ground[0].len());
}

/// Right after it is made, a profile's labels have what they label: the
/// record holds the ground that is drawn, around a curve and at a corner too.
#[test]
fn a_new_surface_profile_holds_the_ground_it_draws() {
    let bulge = (std::f64::consts::PI / 8.0).tan();
    for (offset, points) in [
        (0.0, vec![([10.0, 50.0], 0.0), ([40.0, 50.0], bulge), ([70.0, 80.0], 0.0)]),
        (4.0, vec![([10.0, 50.0], 0.0), ([50.0, 50.0], 0.0), ([50.0, 90.0], 0.0)]),
    ] {
        let (mut app, i) = app();
        let surface = grid_surface(&mut app, "Ground", 10, plane);
        let alignment = alignment_through(&mut app, &points);
        let profile = surface_profile(&mut app, alignment, surface, offset);
        let doc = &app.tabs[i].scene.session.document;
        let data = arch_data(&app, profile);
        assert!(data.profile_pvis().len() > 10);
        assert!(cv::holds_its_ground(doc, profile.value()), "offset {offset}");
    }
}
