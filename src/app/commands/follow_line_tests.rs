//! A line that follows a line of an external reference (#3765): the wall of a
//! plan and the finish 15 mm beside it.

use super::*;
use crate::command::StepInput;
use crate::entities::follow_line as relation;
use document::types::Vector3;
use document::{Document, EntityType, Handle, Line};
use glam::DVec3;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).expect("the command");
}

fn history(app: &OpenCADStudio) -> String {
    let lines = app.command_line.history.iter().map(|e| e.text.as_str());
    lines.collect::<Vec<_>>().join("\n")
}

struct Plan {
    dir: tempfile::TempDir,
    source: Document,
    wall: Handle,
}

impl Plan {
    fn new() -> Self {
        let mut source = Document::new();
        let line = Line::from_points(Vector3::new(100.0, 0.0, 0.0), Vector3::new(500.0, 0.0, 0.0));
        let wall = source.add_entity(EntityType::Line(line)).unwrap();
        let plan = Self { dir: tempfile::tempdir().unwrap(), source, wall };
        plan.write();
        plan
    }

    fn write(&self) {
        let bytes = crate::io::save_to_bytes(&self.source, "dwg", self.source.version).unwrap();
        std::fs::write(self.dir.path().join("plan.dwg"), bytes).unwrap();
    }

    /// The wall from `a` to `b`, in the file.
    fn wall_at(&mut self, a: [f64; 2], b: [f64; 2]) {
        let Some(EntityType::Line(wall)) = self.source.get_entity_mut(self.wall) else {
            panic!("the wall")
        };
        wall.start = Vector3::new(a[0], a[1], 0.0);
        wall.end = Vector3::new(b[0], b[1], 0.0);
        self.write();
    }

    /// A drawing that shows the plan at the origin and once more 1000 higher.
    fn host(&self) -> (OpenCADStudio, [Handle; 2]) {
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].current_path = Some(self.dir.path().join("host.dwg"));
        let doc = &mut app.tabs[i].scene.session.document;
        let mut block = document::tables::BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plan.dwg".into();
        block.handle = doc.allocate_handle();
        doc.block_records.add(block).unwrap();
        let inserts = [0.0, 1000.0].map(|y| {
            let insert = document::entities::Insert::new("PLAN", Vector3::new(0.0, y, 0.0));
            doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap()
        });
        run(&mut app, "XREF Reload PLAN");
        (app, inserts)
    }
}

fn doc(app: &OpenCADStudio) -> &Document {
    &app.tabs[app.active_tab].scene.session.document
}

/// FOLLOWLINE: `picked` followed at `distance` on the side of `side`.
fn follow(app: &mut OpenCADStudio, distance: &str, picked: Handle, at: [f64; 2], side: [f64; 2]) -> Handle {
    let before: Vec<_> = relation::followers(doc(app));
    run(app, "FOLLOWLINE");
    for step in [
        StepInput::Text(distance.into()),
        StepInput::EntityPick(picked, DVec3::new(at[0], at[1], 0.0)),
        StepInput::Point(DVec3::new(side[0], side[1], 0.0)),
        StepInput::Enter,
    ] {
        let _ = app.feed_command(step);
    }
    let made = relation::followers(doc(app)).into_iter().find(|h| !before.contains(h));
    made.unwrap_or_else(|| panic!("no following line: {}", history(app)))
}

fn ends(doc: &Document, line: Handle) -> [f64; 4] {
    let Some(EntityType::Line(line)) = doc.get_entity(line) else {
        panic!("the line")
    };
    [line.start.x, line.start.y, line.end.x, line.end.y].map(|v| (v * 1e6).round() / 1e6)
}

fn status(app: &mut OpenCADStudio, line: Handle) -> String {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[line]);
    app.refresh_properties();
    let doc = doc(app);
    let relation = relation::of(doc, line).expect("it follows");
    let found = crate::scene::follow_line::source_ends(doc, &relation).is_some();
    if found { "found" } else { "missing" }.into()
}

fn reopened(app: &OpenCADStudio, plan: &Plan, format: &str) -> OpenCADStudio {
    let mut saved = doc(app).clone();
    crate::io::xref::strip_resolved_xref_content(&mut saved);
    let bytes = crate::io::save_to_bytes(&saved, format, saved.version).unwrap();
    let path = plan.dir.path().join(format!("host.{format}"));
    let mut read = crate::io::load_bytes_finalized(&path, bytes).unwrap();
    crate::io::xref::resolve_xrefs(&mut read, plan.dir.path());
    crate::scene::follow_line::refresh_opened(&mut read);
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].current_path = Some(path);
    app.tabs[i].scene.session.document = read;
    app
}

#[test]
fn a_reload_and_a_moved_reference_take_the_line_along() {
    let mut plan = Plan::new();
    let (mut app, [low, high]) = plan.host();
    let i = app.active_tab;
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    let upper = follow(&mut app, "15", high, [300.0, 1001.0], [300.0, 940.0]);
    run(&mut app, "LINE 0,-50 400,-50 ");
    assert_eq!(ends(doc(&app), finish), [100.0, 15.0, 500.0, 15.0]);
    assert_eq!(ends(doc(&app), upper), [100.0, 985.0, 500.0, 985.0]);

    // Longer, turned and moved in the plan: both occurrences follow.
    plan.wall_at([0.0, 0.0], [0.0, 800.0]);
    run(&mut app, "XREF Reload PLAN");
    assert_eq!(ends(doc(&app), finish), [-15.0, 0.0, -15.0, 800.0]);
    assert_eq!(ends(doc(&app), upper), [15.0, 1000.0, 15.0, 1800.0]);
    let other = doc(&app).entities().find_map(|entity| match entity {
        EntityType::Line(line) if line.start.y == -50.0 => Some(line.end.x),
        _ => None,
    });
    assert_eq!(other, Some(400.0));
    app.undo_active_tab();
    assert_eq!(ends(doc(&app), finish), [100.0, 15.0, 500.0, 15.0]);
    app.redo_active_tab();
    assert_eq!(ends(doc(&app), finish), [-15.0, 0.0, -15.0, 800.0]);

    // One placement moved: only its line goes along.
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[low]);
    run(&mut app, "MOVE 0,0 7,0");
    assert_eq!(ends(doc(&app), finish), [-8.0, 0.0, -8.0, 800.0]);
    assert_eq!(ends(doc(&app), upper), [15.0, 1000.0, 15.0, 1800.0]);
    app.undo_active_tab();
    assert_eq!(ends(doc(&app), finish), [-15.0, 0.0, -15.0, 800.0]);
    // Mirrored, the line stays on its side of the wall.
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[low]);
    run(&mut app, "MIRROR 0,0 0,10 Y");
    assert_eq!(ends(doc(&app), finish), [15.0, 0.0, 15.0, 800.0]);
}

/// Two open drawings whose reference has the same block handle: each keeps its
/// own way from the objects of the reference to those of the file.
#[test]
fn a_second_drawing_with_the_same_reference_does_not_take_the_first_ones_place() {
    let first = Plan::new();
    let (mut app, [low, _]) = first.host();
    let mut second = Plan::new();
    second.source.add_entity(EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0)))).unwrap();
    second.write();
    let (other, _) = second.host();
    let block = |app: &OpenCADStudio| doc(app).block_records.get("PLAN").unwrap().handle;
    assert_eq!(block(&app), block(&other));
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    assert_eq!(ends(doc(&app), finish), [100.0, 15.0, 500.0, 15.0]);
}

#[test]
fn the_relation_survives_a_save_and_finds_its_own_occurrence() {
    for format in ["dwg", "dxf"] {
        let mut plan = Plan::new();
        let (mut app, [low, high]) = plan.host();
        let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
        let upper = follow(&mut app, "15", high, [300.0, 1001.0], [300.0, 1040.0]);
        // Changed while the host was closed: up to date when it opens.
        plan.wall_at([100.0, 5.0], [600.0, 5.0]);
        let mut again = reopened(&app, &plan, format);
        assert_eq!(ends(doc(&again), finish), [100.0, 20.0, 600.0, 20.0], "{format}");
        assert_eq!(ends(doc(&again), upper), [100.0, 1020.0, 600.0, 1020.0], "{format}");
        // And changed again while it is open.
        plan.wall_at([100.0, 0.0], [700.0, 0.0]);
        run(&mut again, "XREF Reload PLAN");
        assert_eq!(ends(doc(&again), finish), [100.0, 15.0, 700.0, 15.0], "{format}");
        assert_eq!(ends(doc(&again), upper), [100.0, 1015.0, 700.0, 1015.0], "{format}");
    }
}

#[test]
fn a_lost_source_leaves_the_line_and_can_be_replaced() {
    let mut plan = Plan::new();
    let (mut app, [low, _]) = plan.host();
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    run(&mut app, "XREF Unload PLAN");
    assert_eq!(ends(doc(&app), finish), [100.0, 15.0, 500.0, 15.0]);
    assert_eq!(status(&mut app, finish), "missing");
    // Saved while it is unloaded, and found again.
    let again = reopened(&app, &plan, "dwg");
    assert_eq!(ends(doc(&again), finish), [100.0, 15.0, 500.0, 15.0]);
    run(&mut app, "XREF Reload PLAN");
    assert_eq!(status(&mut app, finish), "found");

    plan.source.remove_entity(plan.wall);
    let line = Line::from_points(Vector3::new(0.0, 100.0, 0.0), Vector3::new(200.0, 100.0, 0.0));
    plan.source.add_entity(EntityType::Line(line)).unwrap();
    plan.write();
    run(&mut app, "XREF Reload PLAN");
    assert_eq!(ends(doc(&app), finish), [100.0, 15.0, 500.0, 15.0]);
    assert_eq!(status(&mut app, finish), "missing", "no other line takes its place");
    assert!(history(&app).contains(&crate::tr!("follow-line", "missing", count = 1)));

    let on_line = DVec3::new(300.0, 15.0, 0.0);
    run(&mut app, "FOLLOWLINE");
    for step in [
        StepInput::Text("R".into()),
        StepInput::EntityPick(finish, on_line),
        StepInput::EntityPick(low, DVec3::new(100.0, 101.0, 0.0)),
        StepInput::Enter,
    ] {
        let _ = app.feed_command(step);
    }
    assert_eq!(ends(doc(&app), finish), [0.0, 85.0, 200.0, 85.0]);
    run(&mut app, "FOLLOWLINE");
    for step in [
        StepInput::Text("D".into()),
        StepInput::EntityPick(finish, DVec3::new(100.0, 85.0, 0.0)),
        StepInput::Enter,
    ] {
        let _ = app.feed_command(step);
    }
    assert!(relation::of(doc(&app), finish).is_none());
}

#[test]
fn refclose_keeps_the_followed_line_of_each_xref_placement() {
    use crate::ui::window::refedit_dialog::RefEditDialogMsg;

    let plan = Plan::new();
    let (mut app, [low, high]) = plan.host();
    let i = app.active_tab;
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    let upper = follow(&mut app, "15", high, [300.0, 1001.0], [300.0, 940.0]);
    for (close, dy) in [("REFCLOSE D", 0.0), ("REFCLOSE S", 5.0)] {
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entities(&[low]);
        run(&mut app, "REFEDIT");
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Nested(false));
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Ok);
        app.finish_pending_history(i);
        let copy = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entities(&[copy]);
        run(&mut app, "MOVE 0,0 0,5");
        assert_eq!(ends(doc(&app), copy), [100.0, 5.0, 500.0, 5.0]);
        run(&mut app, close);
        assert!(app.tabs[i].refedit_session.is_none());
        assert_eq!(status(&mut app, finish), "found", "{close}");
        assert_eq!(ends(doc(&app), finish), [100.0, 15.0 + dy, 500.0, 15.0 + dy], "{close}");
        assert_eq!(ends(doc(&app), upper), [100.0, 985.0 + dy, 500.0, 985.0 + dy], "{close}");
    }
    let mut again = reopened(&app, &plan, "dwg");
    assert_eq!(status(&mut again, finish), "found");
    assert_eq!(status(&mut again, upper), "found");
    assert_eq!(ends(doc(&again), finish), [100.0, 20.0, 500.0, 20.0]);
    assert_eq!(ends(doc(&again), upper), [100.0, 990.0, 500.0, 990.0]);
}

#[test]
fn a_line_changed_by_hand_no_longer_follows() {
    let mut plan = Plan::new();
    let (mut app, [low, _]) = plan.host();
    let i = app.active_tab;
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    // Moved together with its source it goes on following.
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[low, finish]);
    run(&mut app, "MOVE 0,0 0,100");
    assert!(relation::of(doc(&app), finish).is_some());
    assert_eq!(ends(doc(&app), finish), [100.0, 115.0, 500.0, 115.0]);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[finish]);
    run(&mut app, "MOVE 0,0 0,1");
    assert!(relation::of(doc(&app), finish).is_none());
    app.undo_active_tab();
    assert!(relation::of(doc(&app), finish).is_some());
    app.redo_active_tab();
    plan.wall_at([0.0, 0.0], [50.0, 0.0]);
    run(&mut app, "XREF Reload PLAN");
    assert_eq!(ends(doc(&app), finish), [100.0, 116.0, 500.0, 116.0]);
}

#[test]
fn lines_of_the_drawing_and_bound_references_are_followed_too() {
    let plan = Plan::new();
    let (mut app, [low, _]) = plan.host();
    let i = app.active_tab;
    let finish = follow(&mut app, "15", low, [300.0, 1.0], [300.0, 40.0]);
    let tiles = follow(&mut app, "10", finish, [300.0, 15.0], [300.0, 40.0]);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[low]);
    run(&mut app, "MOVE 0,0 0,100");
    assert_eq!(ends(doc(&app), finish), [100.0, 115.0, 500.0, 115.0]);
    assert_eq!(ends(doc(&app), tiles), [100.0, 125.0, 500.0, 125.0]);

    run(&mut app, "XREF Bind PLAN");
    assert_eq!(status(&mut app, finish), "found");
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entities(&[low]);
    run(&mut app, "MOVE 0,0 0,100");
    assert_eq!(ends(doc(&app), tiles), [100.0, 225.0, 500.0, 225.0]);
}
