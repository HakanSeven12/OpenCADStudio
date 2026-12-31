//! SHRINKWRAP carried out, at survey coordinates (E 500 000 / N 6 900 000).

use super::*;
use document::entities::{Circle, Line, Point, Text};
use document::Handle;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn line(app: &mut OpenCADStudio, a: (f64, f64), b: (f64, f64)) -> Handle {
    add(app, EntityType::Line(Line::from_points(Vector3::new(E + a.0, N + a.1, a.0 / 10.0), Vector3::new(E + b.0, N + b.1, b.0 / 10.0))))
}

/// Four lines 20 m long that cross 1 m from their ends, and a circle on one
/// corner.
fn frame(app: &mut OpenCADStudio) -> Vec<Handle> {
    vec![
        line(app, (-1.0, 0.0), (19.0, 0.0)),
        line(app, (18.0, -1.0), (18.0, 19.0)),
        line(app, (19.0, 18.0), (-1.0, 18.0)),
        line(app, (0.0, 19.0), (0.0, -1.0)),
        add(app, EntityType::Circle(Circle::from_center_radius(Vector3::new(E + 18.0, N + 18.0, 0.0), 2.0))),
    ]
}

fn named_objects(handles: &[Handle]) -> String {
    handles.iter().map(|h| format!(" OBJECT {:X}", h.value())).collect()
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

/// The objects that carry a name.
fn named(app: &OpenCADStudio) -> Vec<(String, EntityType)> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities().filter_map(|e| Some((string_name::of(&e.common().extended_data)?.to_string(), e.clone()))).collect()
}

#[test]
fn a_typed_line_draws_a_named_outline_as_one_undo_step() {
    let mut app = app();
    let objects = named_objects(&frame(&mut app));
    run(&mut app, &format!(r#"SHRINKWRAP GAP 0.1{objects} NAME "PAD 1""#));
    let found = named(&app);
    let [(name, EntityType::LwPolyline(p))] = found.as_slice() else { panic!("{found:?}") };
    assert_eq!((name.as_str(), p.is_closed, p.vertices.iter().filter(|v| v.bulge != 0.0).count()), ("PAD 1", true, 1));
    assert!(app.tabs[app.active_tab].scene.session.document.app_ids.get(NAME_TAG).is_some());
    let points = crate::entities::curve::entity_curve(&found[0].1).unwrap().tessellate(400.0);
    let area = points.windows(2).map(|w| ((w[0][0] - E) * (w[1][1] - N) - (w[1][0] - E) * (w[0][1] - N)) / 2.0).sum::<f64>().abs();
    let expected = 324.0 + 0.75 * 4.0 * std::f64::consts::PI;
    assert!((area - expected).abs() < 0.01, "{area} {expected}");
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(named(&app).is_empty());
}

#[test]
fn a_space_is_filled_by_a_point_in_it_and_keeps_elevations() {
    let mut app = app();
    let objects = named_objects(&frame(&mut app));
    run(&mut app, &format!("SHRINKWRAP AT {},{} GAP 0 HEIGHTS YES{objects}", E + 5.0, N + 5.0));
    let found = named(&app);
    let [(name, EntityType::Polyline3D(p))] = found.as_slice() else { panic!("{found:?}") };
    assert_eq!((name.as_str(), p.is_closed()), ("Hole 1", true));
    let corner = p.vertices.iter().find(|v| (v.position.x - E - 18.0).abs() < 1e-6 && (v.position.y - N).abs() < 1e-6).unwrap();
    assert!((corner.position.z - 1.8).abs() < 1e-6, "{corner:?}");
}

#[test]
fn several_outlines_are_numbered_and_take_the_objects_own_tag() {
    let mut app = app();
    for (k, x) in [0.0, 30.0].into_iter().enumerate() {
        let mut p = LwPolyline::new();
        p.vertices = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0)].iter().map(|(a, b)| LwVertex::new(Vector2::new(E + x + a, N + b))).collect();
        p.is_closed = true;
        let mut record = ExtendedDataRecord::new("VendorName");
        record.add_value(XDataValue::String(format!("KB0{k}")));
        p.common.extended_data.add_record(record);
        let h = add(&mut app, EntityType::LwPolyline(p));
        let i = app.active_tab;
        app.tabs[i].scene.session.selection_set.selected.insert(h);
    }
    run(&mut app, r#"SHRINKWRAP GAP 1 NAME "PAD""#);
    let names: Vec<_> = named(&app).into_iter().map(|n| n.0).collect();
    assert_eq!(names, ["KB00", "KB01", "PAD 1", "PAD 2"]);
    let last = named(&app).pop().unwrap().1;
    assert_eq!(string_name::record(&last.common().extended_data), Some(("VendorName", "PAD 2")));
}

fn text_path(app: &OpenCADStudio, h: Handle) -> Vec<[f64; 3]> {
    let request = Request { texts: true, objects: vec![h], ..Request::default() };
    app.shrink_wrap_paths(app.active_tab, &request).0.remove(0).points
}

#[test]
fn points_are_wrapped_and_texts_when_asked() {
    let mut app = app();
    let mut t = Text::with_value("SURVEY", Vector3::new(E, N, 5.0));
    t.height = 2.0;
    let mut all = vec![add(&mut app, EntityType::Text(Box::new(t)))];
    for (x, y) in [(0.0, -1.0), (20.0, -1.0), (20.0, 5.0)] {
        let mut p = Point::new();
        p.location = Vector3::new(E + x, N + y, 0.0);
        all.push(add(&mut app, EntityType::Point(p)));
    }
    let reaches_the_text = |p: &LwPolyline| p.vertices.iter().any(|v| v.location.x < E + 5.0 && v.location.y > N + 1.0);
    run(&mut app, &format!("SHRINKWRAP GAP 100{}", named_objects(&all)));
    let found = named(&app);
    let [(_, EntityType::LwPolyline(p))] = found.as_slice() else { panic!("{found:?}") };
    assert!(!reaches_the_text(p), "left out");
    let only_text = named_objects(&all[..1]);
    run(&mut app, &format!("SHRINKWRAP GAP 100{only_text}"));
    assert_eq!(named(&app).len(), 1, "nothing but a text");
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    run(&mut app, &format!("SHRINKWRAP GAP 100 TEXTS YES{}", named_objects(&all)));
    let found = named(&app);
    let [(name, EntityType::LwPolyline(p))] = found.as_slice() else { panic!("{found:?}") };
    assert_eq!(name, "Outline 1");
    for (x, y) in [(20.0, -1.0), (20.0, 5.0)] {
        assert!(p.vertices.iter().any(|v| (v.location.x - E - x).abs() < 1e-6 && (v.location.y - N - y).abs() < 1e-6));
    }
    assert!(reaches_the_text(p));
    let boxes = text_path(&app, all[0]);
    assert!(boxes[2][1] - N > 2.0 && boxes[2][1] - N < 2.6 && (boxes[0][2] - 5.0).abs() < 1e-6, "{boxes:?}");
}

#[test]
fn a_refusal_draws_nothing() {
    let mut app = app();
    let l = line(&mut app, (0.0, 0.0), (9.0, 0.0));
    let l = named_objects(&[l]);
    let count = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.entities().count();
    let before = count(&app);
    for bad in [l.clone(), format!("MODE HOLES{l}"), "GAP 1".into(), "OBJECT FFFFF".into(), format!("LAYER \"none\"{l}")] {
        run(&mut app, &format!("SHRINKWRAP {bad}"));
        assert_eq!(count(&app), before, "{bad}");
    }
}

#[test]
fn the_panel_previews_applies_and_clears_the_preview_when_closed() {
    let mut app = app();
    let i = app.active_tab;
    let all = frame(&mut app);
    app.tabs[i].scene.session.selection_set.selected.extend(all);
    run(&mut app, "SHRINKWRAP");
    assert_eq!(app.active_modal, Some(ModalKind::ShrinkWrap));
    assert_eq!(app.tabs[i].scene.previews.preview_wires.len(), 1);
    let _ = app.update(Message::ShrinkWrap(ShrinkWrapMsg::Holes(true)));
    let state = app.dialogs.shrink_wrap_dialog.as_ref().unwrap();
    assert_eq!((state.ready, state.default_name.as_str()), (true, "Hole 1"));
    let _ = app.update(Message::ShrinkWrap(ShrinkWrapMsg::PickInside));
    assert_eq!(app.active_modal, None);
    app.shrink_wrap_picked(&format!(" POINTS {},{}", E + 5.0, N + 5.0));
    assert_eq!(app.active_modal, Some(ModalKind::ShrinkWrap));
    let _ = app.update(Message::ShrinkWrap(ShrinkWrapMsg::Name("PIT".into())));
    let _ = app.update(Message::ShrinkWrap(ShrinkWrapMsg::Apply));
    assert_eq!(named(&app).into_iter().map(|n| n.0).collect::<Vec<_>>(), ["PIT"]);
    let _ = app.update(Message::ShrinkWrap(ShrinkWrapMsg::Holes(false)));
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());
    let _ = app.update(Message::CloseModal);
    assert!(app.tabs[i].scene.previews.preview_wires.is_empty() && app.dialogs.shrink_wrap_dialog.is_none());
}

/// A block counts by its lines, not by the text in it.
#[test]
fn a_text_in_a_block_is_left_out_and_its_lines_stay() {
    let mut app = app();
    let i = app.active_tab;
    let mut pad = LwPolyline::new();
    pad.vertices = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0)].iter().map(|(x, y)| LwVertex::new(Vector2::new(*x, *y))).collect();
    pad.is_closed = true;
    let mut label = Text::with_value("SURVEY", Vector3::new(0.0, 20.0, 0.0));
    label.height = 2.0;
    app.tabs[i].scene.define_block_raw("PAD", Vector3::ZERO, vec![EntityType::LwPolyline(pad), EntityType::Text(Box::new(label))]);
    let pad = add(&mut app, EntityType::Insert(Box::new(document::entities::Insert::new("PAD", Vector3::new(E, N, 0.0)))));
    let all = named_objects(&[pad]);
    let top = |app: &OpenCADStudio| {
        let found = named(app);
        let Some((_, EntityType::LwPolyline(p))) = found.last() else { panic!("{found:?}") };
        p.vertices.iter().map(|v| v.location.y - N).fold(f64::MIN, f64::max)
    };
    run(&mut app, &format!("SHRINKWRAP GAP 100{all}"));
    assert!((top(&app) - 9.0).abs() < 1e-3, "{}", top(&app));
    run(&mut app, &format!("SHRINKWRAP GAP 100 TEXTS YES{all}"));
    assert!(top(&app) > 20.0, "{}", top(&app));
}

/// The box around a turned text is turned with it.
#[test]
fn a_turned_text_has_a_turned_box() {
    let mut app = app();
    let mut t = Text::with_value("SURVEY", Vector3::new(E, N, 0.0));
    (t.height, t.rotation) = (2.0, std::f64::consts::FRAC_PI_6);
    let h = add(&mut app, EntityType::Text(Box::new(t)));
    let b = text_path(&app, h);
    let side = |k: usize| (b[k + 1][0] - b[k][0], b[k + 1][1] - b[k][1]);
    let ((x, y), (u, v)) = (side(0), side(1));
    assert!((y.atan2(x) - std::f64::consts::FRAC_PI_6).abs() < 1e-3, "{b:?}");
    assert!(x.hypot(y) > 6.0 && u.hypot(v) < 3.0 && (x * u + y * v).abs() < 1e-6, "{b:?}");
}
