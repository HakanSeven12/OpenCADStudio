//! Chainages on an alignment with a part the drawing library cannot draw
//! (a transition of a shape it does not decode): made-up alignments near
//! E 500,000, N 6,900,000 (no real place). The undrawn part is made by
//! changing a drawn transition's stored shape code to one the library
//! keeps but does not draw; the same alignment with the drawn shape gives
//! the right chainages.

use super::*;
use document::classes::aec::civil::{add_alignment, add_curb_return_with, CurbReturnCurve, SpiralShape};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;
/// The curb return's transitions and arc: 20 m in, 30 m out, radius 60.
const SPIRAL_IN: f64 = 20.0;
const SPIRAL_OUT: f64 = 30.0;
/// How near the drawn curb return (the reference) is to the true
/// alignment past a transition: its line measures each transition along
/// the library's 1 m chords, 0.06 mm short over the two (the undrawn one
/// counts the stored lengths, which are exact), and the library ends its
/// drawn spiral out 0.26 mm from where the straight after it is stored, so
/// the drawn straight leans by that much.
const CHORDS: f64 = 5e-4;

fn v(x: f64, y: f64) -> Vector2 {
    Vector2::new(E + x, N + y)
}

/// A metre drawing holding a curb return between two straight roads: in
/// 5 m along the first, a 20 m transition, the arc, a 30 m transition, out
/// `overlaps.1` m along the second.
fn curb_return(overlaps: (f64, f64)) -> (document::Document, Handle) {
    let mut doc = document::Document::new();
    doc.header.insertion_units = 6;
    let a = add_alignment(&mut doc, "AL1", &[v(0.0, 0.0), v(400.0, 0.0)], None).unwrap();
    let b = add_alignment(&mut doc, "AL2", &[v(200.0, -200.0), v(200.0, 200.0)], None).unwrap();
    let curve = CurbReturnCurve::SpiralCurveSpiral { spiral_in: SPIRAL_IN, radius: 60.0, spiral_out: SPIRAL_OUT, shape: SpiralShape::Clothoid };
    let h = add_curb_return_with(&mut doc, "CR", a, -10.0, b, -10.0, true, curve, overlaps, None).unwrap();
    (doc, h)
}

/// The same curb return drawn (the right chainages) and with its two
/// transitions undrawn.
fn pair(overlaps: (f64, f64)) -> (document::Document, Handle, document::Document, Handle) {
    let (drawn, h) = curb_return(overlaps);
    let (mut undrawn, g) = curb_return(overlaps);
    crate::entities::alignment_gaps::undraw(&mut undrawn, g);
    (drawn, h, undrawn, g)
}

fn p2(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.y)
}

fn lerp(a: DVec2, b: DVec2, t: f64) -> DVec2 {
    a + (b - a) * t
}

/// A point halfway along each drawn piece of the drawn curb return, with
/// whether that piece is a transition (undrawn in the other).
fn samples(drawn: &document::Document, h: Handle) -> Vec<(DVec2, bool)> {
    let parts = alignment_parts(drawn.get_entity(h).unwrap()).unwrap();
    parts
        .pieces
        .iter()
        .map(|(kind, _, pts)| (if pts.len() == 2 { lerp(pts[0], pts[1], 0.5) } else { pts[pts.len() / 2] }, *kind == document::classes::aec::civil::AlignmentPiece::Spiral)).collect()
}

/// The fault as it was: past an undrawn transition every chainage came out
/// short by what the transition is longer than its chord, and a point
/// across from it was given a chainage on that chord. Only what was there
/// before is used, so this also runs on the code before the fix.
#[test]
fn chainages_past_an_undrawn_transition_count_its_stored_length() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = station_offset_reader(drawn.get_entity(h).unwrap()).unwrap();
    let read = station_offset_reader(undrawn.get_entity(g).unwrap()).unwrap();
    let points = samples(&drawn, h);
    assert_eq!(points.len(), 5, "line, transition, arc, transition, line");
    // Before the first transition: as before (the two lines are summed in
    // a different order, so to a nanometre, not the last bit).
    let (p, _) = points[0];
    let (want, got) = (right(p.x, p.y).unwrap(), read(p.x, p.y).unwrap());
    assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9);
    // Across from a transition: no chainage.
    for &(p, spiral) in &points {
        if spiral {
            assert_eq!(read(p.x, p.y), None, "a point across from an undrawn transition has no chainage");
        }
    }
    // On the arc between them and on the straight after: the right chainage.
    for &(p, _) in [points[2], points[4]].iter() {
        let (want, got) = (right(p.x, p.y).unwrap(), read(p.x, p.y).expect("a chainage"));
        assert!((got.0 - want.0).abs() < CHORDS, "chainage {} should be {}", got.0, want.0);
        assert!((got.1 - want.1).abs() < CHORDS);
    }
}

/// An alignment with every part drawn gives the numbers it gave before,
/// to the last bit: the station is the start plus the distance along.
#[test]
fn an_alignment_with_every_part_drawn_reads_as_before() {
    let (drawn, h) = curb_return((5.0, 5.0));
    let mut doc = document::Document::new();
    doc.header.insertion_units = 6;
    let vc = document::classes::aec::civil::VertexCurve::SpiralCurveSpiral { spiral_in: 40.0, radius: 150.0, spiral_out: 40.0 };
    let mc = document::classes::aec::civil::add_alignment_with_curves_at(&mut doc, "MC1", 1000.0, &[v(0.0, 0.0), v(300.0, 0.0), v(500.0, 200.0)], document::classes::aec::civil::VertexCurve::None, &[vc], None).unwrap();
    for e in [drawn.get_entity(h).unwrap(), doc.get_entity(mc).unwrap()] {
        let a = Alignment::of(e).unwrap();
        assert!(a.undrawn.is_empty());
        assert_eq!(a.runs, vec![Run { d0: 0.0, d1: a.length(), raw0: Some(a.start) }]);
        assert_eq!(a.end().to_bits(), (a.start + a.length()).to_bits());
        assert_eq!(a.span().to_bits(), a.length().to_bits());
        for k in 0..=40 {
            let d = a.length() * f64::from(k) / 40.0;
            assert_eq!(a.raw_at(d).unwrap().to_bits(), (a.start + d).to_bits());
            let s = a.start + d;
            assert_eq!(a.distance_at(s).unwrap().to_bits(), (s - a.start).clamp(0.0, a.length()).to_bits());
        }
        // Past either end the place is held to the end, as before.
        assert_eq!(a.distance_at(a.start - 5.0), Some(0.0));
        assert_eq!(a.distance_at(a.end() + 5.0), Some(a.length()));
        let p = a.at(a.start + 10.0, 2.0).unwrap();
        let (s, o) = a.station_offset(p2(p)).unwrap();
        assert!((s - (a.start + 10.0)).abs() < 1e-6 && (o - 2.0).abs() < 1e-6);
        assert!(a.notes(&|s| format!("{s}")).is_empty());
    }
}

/// The two undrawn transitions are two gaps, each counted at its stored
/// length: the stations at either end of each are the drawn curb return's.
#[test]
fn two_undrawn_transitions_are_two_gaps_each_at_its_stored_length() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    let a = Alignment::of(undrawn.get_entity(g).unwrap()).unwrap();
    let keys = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap().key_chainages();
    assert_eq!(keys.len(), 6, "start, the four ends of the transitions, end: {keys:?}");
    assert_eq!(a.undrawn.len(), 2);
    for (u, (from, to)) in a.undrawn.iter().zip([(keys[1], keys[2]), (keys[3], keys[4])]) {
        assert!((u.from.unwrap() - from).abs() < CHORDS && (u.to.unwrap() - to).abs() < CHORDS, "{u:?} should run {from} to {to}");
    }
    assert!((a.undrawn[0].to.unwrap() - a.undrawn[0].from.unwrap() - SPIRAL_IN).abs() < 1e-9);
    assert!((a.undrawn[1].to.unwrap() - a.undrawn[1].from.unwrap() - SPIRAL_OUT).abs() < 1e-9);
    assert!((a.end() - right.end()).abs() < CHORDS, "{} should be {}", a.end(), right.end());
    // Before, inside and after each gap.
    for s in [keys[0] + 2.0, keys[1] + 5.0, (keys[2] + keys[3]) / 2.0, keys[3] + 10.0, keys[5] - 2.0] {
        let inside = a.undrawn_at(s).is_some();
        assert_eq!(inside, [keys[1] + 5.0, keys[3] + 10.0].contains(&s));
        match a.at(s, 1.5) {
            None => assert!(inside, "station {s} should be placed"),
            Some(p) => {
                assert!(!inside, "station {s} is on an undrawn part");
                assert!(p2(p).distance(p2(right.at(s, 1.5).unwrap())) < CHORDS, "station {s}");
                let (back, o) = a.station_offset(p2(p)).unwrap();
                assert!((back - s).abs() < 1e-9 && (o - 1.5).abs() < 1e-9, "read back: {back} {o}");
            }
        }
        assert_eq!(a.contains(s), !inside);
    }
    let notes = a.notes(&|s| format!("{s:.3}"));
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains(&format!("{:.3}", keys[1])) && notes[0].contains(&format!("{:.3}", keys[2])), "{notes:?}");
}

/// Undrawn parts before the first drawn piece and after the last (the
/// curb return writer always puts a straight at each end, so the gaps are
/// given to the drawn curb return here; where they come from is tested
/// with the elements in the model): the stations count on from the start
/// plus the first part's length, and end the last part's length past the
/// drawn line's end.
#[test]
fn an_undrawn_part_at_the_start_and_at_the_end() {
    use crate::entities::alignment_gaps::Gap;
    let (drawn, h) = curb_return((5.0, 5.0));
    let e = drawn.get_entity(h).unwrap();
    let right = Alignment::of(e).unwrap();
    let mut a = Alignment::of(e).unwrap();
    let Some(Curve::Polyline(pl)) = crate::modules::civil::point_intersect::alignment_curve(e) else { panic!() };
    let gaps = [Gap { after: None, length: Some(7.0) }, Gap { after: Some(a.pieces.len() - 1), length: Some(9.0) }];
    (a.runs, a.undrawn, a.undrawn_at_end) = runs(&pl, a.length(), a.start, &a.pieces, &gaps);
    assert_eq!(a.undrawn, vec![Undrawn { from: Some(a.start), to: Some(a.start + 7.0) }, Undrawn { from: Some(right.end() + 7.0), to: Some(right.end() + 16.0) }]);
    assert_eq!(a.end(), right.end() + 16.0);
    // Before, inside and after each.
    for (s, inside) in [(a.start + 3.0, true), (a.start + 7.0 + 10.0, false), (right.end() + 7.0 - 1.0, false), (right.end() + 7.0 + 4.0, true)] {
        assert_eq!(a.undrawn_at(s).is_some(), inside, "station {s}");
        match a.at(s, 0.5) {
            Some(p) => assert!(!inside && p2(p).distance(p2(right.at(s - 7.0, 0.5).unwrap())) < 1e-9, "station {s}"),
            None => assert!(inside, "station {s}"),
        }
    }
    // Nothing is held to an end that is undrawn.
    assert_eq!(a.at(a.start - 1.0, 0.0), None);
    assert_eq!(a.at(a.end() + 1.0, 0.0), None);
    let p = p2(right.at(right.start + 2.0, 0.0).unwrap());
    assert!((a.station_offset(p).unwrap().0 - (right.start + 9.0)).abs() < 1e-9);
}

/// A gap whose length is not stored: nothing past its start is known, and
/// the notes say so.
#[test]
fn past_an_undrawn_part_of_unknown_length_nothing_is_known() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let keys = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap().key_chainages();
    let e = undrawn.get_entity(g).unwrap();
    let mut a = Alignment::of(e).unwrap();
    let EntityType::Extended(x) = e else { panic!() };
    let ExtendedEntityData::Civil(data) = &x.data else { panic!() };
    let drawn_pieces: Vec<_> = data.alignment_pieces_with_curvature().into_iter().filter(|(_, _, p)| p.len() >= 2).collect();
    let mut gaps = crate::entities::alignment_gaps::gaps(data, &drawn_pieces);
    gaps[0].length = None;
    let Some(Curve::Polyline(pl)) = crate::modules::civil::point_intersect::alignment_curve(e) else { panic!() };
    (a.runs, a.undrawn, a.undrawn_at_end) = runs(&pl, a.length(), a.start, &a.pieces, &gaps);
    assert!((a.end() - keys[1]).abs() < 1e-6, "the stations known end where the gap starts");
    assert!(a.at(keys[0] + 2.0, 0.0).is_some());
    for s in [keys[1] + 5.0, keys[3] - 2.0, keys[5] - 2.0] {
        assert_eq!(a.at(s, 0.0), None, "station {s}");
        assert!(!a.contains(s));
    }
    let far = right_end_point(&drawn, h);
    assert_eq!(a.station_offset(far), None);
    assert!(a.foot_undrawn(far));
    let notes = a.notes(&|s| format!("{s:.3}"));
    assert_eq!(notes.len(), 1, "nothing past the first part of unknown length: {notes:?}");
    assert!(notes[0].contains("not stored"), "{notes:?}");
}

fn right_end_point(drawn: &document::Document, h: Handle) -> DVec2 {
    let a = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    p2(a.at(a.end() - 1.0, 0.0).unwrap())
}

/// A station equation after the gaps (the writer adds equations only to
/// alignments it writes plainly, so it is set on the alignment read): the
/// stations shown past it are the drawn curb return's, and a station shown
/// on a gap has no chainage.
#[test]
fn station_equations_count_on_past_the_gaps() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let mut right = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    let mut a = Alignment::of(undrawn.get_entity(g).unwrap()).unwrap();
    let keys = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap().key_chainages();
    let equation = (keys[2] + 2.0, 500.0, 1.0);
    right.equations = vec![equation];
    a.equations = vec![equation];
    let last = samples(&drawn, h)[4].0;
    let (want, got) = (right.station_offset(last).unwrap().0, a.station_offset(last).unwrap().0);
    assert!((a.station(got) - right.station(want)).abs() < CHORDS, "{} should be {}", a.station(got), right.station(want));
    assert!(a.station(got) > 500.0, "past the equation");
    let line = RoadLine(a);
    assert!(line.chainage_of(line.shown(got)).is_some());
    let gap = line.undrawn_spans()[1];
    assert!(line.shown(gap.0) > 500.0, "the second gap is past the equation");
    assert_eq!(line.chainage_of(line.shown((gap.0 + gap.1) / 2.0)), None);
    let notes = line.notes(&|s| format!("{s:.3}"));
    assert!(notes[1].contains(&format!("{:.3}", line.shown(gap.0))), "the gap past the equation by the station shown: {notes:?}");
    assert!(notes[0].contains(&format!("{:.3}", keys[1])), "the gap before it as it is: {notes:?}");
}

/// The road line the cut/fill map, section volumes, EXTENDGRADE and Quick
/// Profile step along: no place on a gap, the right place after it, the
/// gap's ends as key chainages and steps, no step inside it.
#[test]
fn the_road_line_places_nothing_on_a_gap() {
    use crate::modules::civil::cutfill::alignment::Alignment as Line;
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap();
    let line = RoadLine::of(undrawn.get_entity(g).unwrap()).unwrap();
    let keys = right.key_chainages();
    assert_eq!(line.key_chainages().len(), keys.len());
    for (a, b) in line.key_chainages().iter().zip(&keys) {
        assert!((a - b).abs() < CHORDS, "{a} should be {b}");
    }
    for c in [keys[0] + 1.0, keys[1] + 3.0, keys[3] + 3.0, keys[5] - 1.0] {
        let inside = line.undrawn_at(c);
        match Line::at(&line, c) {
            None => assert!(inside, "chainage {c}"),
            Some(p) => {
                let q = Line::at(&right, c).unwrap();
                assert!(!inside && (p.east - q.east).hypot(p.north - q.north) < CHORDS, "chainage {c}");
                assert!((p.direction[0] - q.direction[0]).abs() < 1e-4 && (p.direction[1] - q.direction[1]).abs() < 1e-4);
            }
        }
    }
    let steps = crate::modules::civil::quick_profile_steps::steps(&line, 5.0);
    assert!(steps.iter().all(|c| !line.undrawn_at(*c)), "{steps:?}");
    for end in line.undrawn_ends() {
        assert!(steps.iter().any(|c| (c - end).abs() < 1e-9), "{end} is a step: {steps:?}");
    }
    assert!(line.round_chainages(5.0).iter().any(|c| line.undrawn_at(*c)), "the test has a round chainage on a gap");
}

/// The readers the other commands take: Quick Profile's surface sampling
/// (stations along), the corridor points' pick (`station_on`).
#[test]
fn the_station_readers_have_no_station_on_a_gap() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = StationReader::of(drawn.get_entity(h).unwrap()).unwrap();
    let read = StationReader::of(undrawn.get_entity(g).unwrap()).unwrap();
    assert!((read.length() - right.length()).abs() < CHORDS);
    for (p, spiral) in samples(&drawn, h) {
        match read.at(p.x, p.y) {
            None => assert!(spiral),
            Some(s) => {
                assert!(!spiral);
                assert!((s - right.at(p.x, p.y).unwrap()).abs() < CHORDS);
                assert!((station_on(undrawn.get_entity(g).unwrap(), [p.x, p.y]).unwrap() - s).abs() < 1e-12);
            }
        }
    }
}

fn command(doc: &document::Document, h: Handle, kind: Kind) -> (AlignmentPointCommand, CmdResult) {
    use crate::command::PickInjection;
    let mut c = AlignmentPointCommand::new(kind);
    c.inject_picked_entity(doc.get_entity(h).unwrap().clone());
    c.inject_picked_from(doc);
    let r = c.on_entity_pick(h, DVec3::ZERO);
    (c, r)
}

fn error(r: Option<CmdResult>) -> String {
    match r {
        Some(CmdResult::ReportError(e)) => e,
        Some(_) => panic!("an error, not another answer"),
        None => panic!("an error, not nothing"),
    }
}

/// Station/Offset: the gaps are named when the alignment is picked; a
/// station on one is refused; a station past them is placed where the drawn
/// curb return has it.
#[test]
fn station_offset_refuses_a_station_on_a_gap_and_places_one_past_it() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    let keys = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap().key_chainages();
    let (mut c, picked) = command(&undrawn, g, Kind::StationOffset);
    let CmdResult::ReportMessage(said) = picked else { panic!("the gaps are named") };
    assert!(said.contains("not drawn") && said.lines().count() == 2, "{said}");
    assert!(error(c.on_text_input(&format!("{}", keys[1] + 5.0))).contains("not drawn"));
    let past = keys[3] - 1.0;
    assert!(matches!(c.on_text_input(&format!("{past}")), Some(CmdResult::NeedPoint)));
    assert!(matches!(c.on_text_input("2"), Some(CmdResult::NeedPoint)));
    let (at, _) = c.queue.front().copied().expect("a point");
    assert!(p2(at).distance(p2(right.at(past, 2.0).unwrap())) < CHORDS);
    // Before the gap: as the drawn one.
    let (mut c, _) = command(&undrawn, g, Kind::StationOffset);
    assert!(matches!(c.on_text_input("1"), Some(CmdResult::NeedPoint)));
    c.on_text_input("0");
    let (at, _) = c.queue.front().copied().unwrap();
    assert!(p2(at).distance(p2(right.at(1.0 + right.start, 0.0).unwrap())) < 1e-9);
}

/// Divide places no point on a gap and the others where they belong;
/// Measure likewise; a pick across from a gap is refused (Radial and the
/// station prompt); an imported row on a gap is reported and left out.
#[test]
fn divide_measure_radial_and_import_leave_out_the_gaps() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    let (mut c, _) = command(&undrawn, g, Kind::Divide);
    let all: Vec<f64> = { c.segments = 40; c.stations() };
    let placed = c.placed(all.clone(), 0.0);
    let a = c.alignment.as_ref().unwrap();
    let off: Vec<f64> = all.iter().copied().filter(|s| a.undrawn_at(*s).is_some()).collect();
    assert!(!off.is_empty() && placed.len() == all.len() - off.len());
    for (s, (p, _)) in all.iter().filter(|s| a.undrawn_at(**s).is_none()).zip(&placed) {
        assert!(p2(*p).distance(p2(right.at(*s, 0.0).unwrap())) < CHORDS, "station {s}");
    }
    assert!((all[all.len() - 1] - right.end()).abs() < CHORDS, "divided to the true end");

    let points = samples(&drawn, h);
    let (mut c, _) = command(&undrawn, g, Kind::Radial);
    let CmdResult::ReportError(e) = c.on_point(DVec3::new(points[1].0.x, points[1].0.y, 0.0)) else { panic!("refused") };
    assert!(e.contains("not drawn"), "{e}");
    let CmdResult::ReportMessage(said) = c.on_point(DVec3::new(points[4].0.x, points[4].0.y, 0.0)) else { panic!("placed") };
    let want = format_station_with(right.station_offset(points[4].0).unwrap().0, c.station_places);
    assert!(said.contains(&want), "{said} should give station {want}");

    let keys = RoadLine::of(drawn.get_entity(h).unwrap()).unwrap().key_chainages();
    let file = format!("{} 0\n{} 1\n{} 0\n", keys[0] + 1.0, keys[1] + 4.0, keys[5] - 1.0);
    let mut c = AlignmentPointCommand::import(file);
    c.format = 1;
    use crate::command::PickInjection;
    c.inject_picked_entity(undrawn.get_entity(g).unwrap().clone());
    c.step = Step::Alignment;
    c.inject_picked_from(&undrawn);
    let (points, lines) = c.imported();
    assert_eq!(points.len(), 2);
    assert!(p2(points[1].0).distance(p2(right.at(keys[5] - 1.0, 0.0).unwrap())) < CHORDS);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("not drawn"));
}

/// At Geometry Points gives no point a station that is not its own.
#[test]
fn geometry_points_keep_their_stations() {
    let (drawn, h, undrawn, g) = pair((5.0, 5.0));
    let right = Alignment::of(drawn.get_entity(h).unwrap()).unwrap();
    let a = Alignment::of(undrawn.get_entity(g).unwrap()).unwrap();
    let points = a.geometry_points();
    assert!(!points.is_empty());
    for (p, s) in points {
        if let Some(t) = right.station_of(p) {
            // A PI off the line reads its foot: compare the points on it.
            if right.station_offset(p).is_some_and(|(_, o)| o.abs() < 1e-6) {
                assert!((s - t).abs() < CHORDS, "{p:?}: {s} should be {t}");
            }
        }
    }
}

