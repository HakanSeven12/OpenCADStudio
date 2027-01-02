use super::*;
use crate::entities::arch;
use crate::ui::window::arch_styles::ArchStylesMsg as M;
use document::EntityType;

fn run(app: &mut OpenCADStudio, command: &str, answers: &[&str]) {
    let task = app.run_command_line(command);
    app.drive_headless_task(task).unwrap();
    for answer in answers {
        let task = app.feed_active_cmd(answer);
        app.drive_headless_task(task).unwrap();
    }
}

fn send(app: &mut OpenCADStudio, msg: M) {
    let _ = app.update(Message::ArchStyles(msg));
}

fn state(app: &OpenCADStudio) -> &State {
    app.dialogs.arch_styles_dialog.as_ref().expect("the manager is open")
}

fn entity<'a>(app: &'a OpenCADStudio, class: &str) -> &'a EntityType {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.entities().find(|entity| arch::class(entity) == Some(class)).expect("it was made")
}

fn points(drawn: crate::entities::proxy_graphics::Decoded) -> Vec<Vec<[f64; 3]>> {
    drawn.polylines.iter().map(|line| line.points.to_vec()).collect()
}

/// A wall 10 long with a door, in metres.
fn building() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    run(&mut app, "WALLADD", &["0.2", "3", "0,0", "10,0", ""]);
    let wall = entity(&app, "AEC_WALL").common().handle;
    let mut door = crate::modules::surface::command::SurfaceRequest {
        command: "DOORADD",
        objects: Default::default(),
        picks: Default::default(),
        points: Vec::new(),
        values: [("width", 0.9), ("height", 2.1)].into_iter().collect(),
        texts: Default::default(),
    };
    door.picks[0].push((wall, glam::DVec3::new(5.0, 0.0, 0.0)));
    app.building(i, &door).unwrap();
    app
}

/// A new wall style with two layers, given to the wall, draws it with both;
/// one that is used stays, and an unused one goes.
#[test]
fn a_wall_takes_a_style_made_in_the_manager() {
    let mut app = building();
    let wall = entity(&app, "AEC_WALL").common().handle;
    run(&mut app, "WALLSTYLE", &[]);
    assert_eq!(app.active_modal, Some(ModalKind::ArchStyles));
    assert_eq!(state(&app).rows.len(), 1, "the one the wall made");
    let first = state(&app).rows[0].clone();
    assert!(first.uses > 0 && !first.free);

    send(&mut app, M::New);
    assert_eq!(state(&app).rows.len(), 2);
    let new = state(&app).picked.expect("the copy is picked");
    assert_ne!(new, first.style);
    send(&mut app, M::Name("Cavity".into()));
    send(&mut app, M::Width(0, "0.1".into()));
    send(&mut app, M::Offset(0, "bw*-0.5".into()));
    send(&mut app, M::AddPart);
    send(&mut app, M::PartName(1, "Brick".into()));
    send(&mut app, M::Offset(1, "0.1+BW*-0.5".into()));
    send(&mut app, M::Apply);
    assert_eq!(state(&app).said, None);
    assert_eq!(state(&app).name, "Cavity");
    let parts = state(&app).form.parts.clone().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!((parts[0].offset.as_str(), parts[1].name.as_str()), ("BW*-0.5", "Brick"));

    let i = app.active_tab;
    let before = arch::wall_outline(entity(&app, "AEC_WALL"));
    let lines = |app: &OpenCADStudio| {
        let document = &app.tabs[i].scene.session.document;
        arch::decoded(document.get_entity(wall).unwrap(), document).map(points)
    };
    let was = lines(&app);
    app.tabs[i].scene.select_entity(wall, true);
    app.refresh_properties();
    let _ = app.write_arch_style("Cavity");
    let document = &app.tabs[i].scene.session.document;
    assert_eq!(styles::style_of(document, wall), Some(new));
    assert_eq!(arch::wall_outline(entity(&app, "AEC_WALL")), before, "its size is its own");
    assert_ne!(lines(&app), was, "the line between the layers shows");

    // In use now: it cannot go. The old one can.
    send(&mut app, M::Pick(new));
    send(&mut app, M::Delete);
    assert_eq!(state(&app).rows.len(), 2);
    send(&mut app, M::Pick(first.style));
    send(&mut app, M::Delete);
    assert_eq!(state(&app).rows.iter().map(|row| row.style).collect::<Vec<_>>(), [new]);

    // What is stored comes back from a DWG.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("wall.dwg");
    crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();
    let read = crate::io::load_file(&path).unwrap();
    let listed = styles::styles(&read, "AEC_WALL_STYLES");
    assert_eq!(listed.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(), ["Cavity"]);
    assert_eq!(styles::form(&read, listed[0].0).unwrap().parts.unwrap().len(), 2);
}

/// A wider frame leaves the middle of a door where it was, one undo takes the
/// style back, and what is no length is refused.
#[test]
fn a_door_keeps_its_middle_when_its_style_changes() {
    let mut app = building();
    let middle = |app: &OpenCADStudio| {
        let i = app.active_tab;
        let document = &app.tabs[i].scene.session.document;
        points(arch::decoded(entity(app, "AEC_DOOR"), document).expect("it draws"))
    };
    let was = middle(&app);
    run(&mut app, "DOORSTYLE", &[]);
    let at = |app: &OpenCADStudio, field: &str| {
        state(app).form.lengths.iter().position(|(known, ..)| *known == field).expect("a door has it")
    };
    let width = at(&app, "frame_width");
    send(&mut app, M::Length(width, "wide".into()));
    send(&mut app, M::Apply);
    assert!(state(&app).said.is_some());
    assert_eq!(middle(&app), was);
    send(&mut app, M::Length(width, "0.15".into()));
    send(&mut app, M::Apply);
    assert_eq!(state(&app).said, None);
    assert_ne!(middle(&app), was);
    let i = app.active_tab;
    let document = &app.tabs[i].scene.session.document;
    let seat = arch::opening_middle(document, entity(&app, "AEC_DOOR").common().handle).expect("it is in the wall");
    assert!((seat.x - 5.0).abs() < 1e-9 && seat.y.abs() < 1e-9, "{seat:?}");
    run(&mut app, "UNDO 1", &[]);
    assert_eq!(middle(&app), was);
}

/// Every kind without a style makes its first one, and a copy of that.
#[test]
fn every_kind_makes_its_first_style_and_a_copy() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, "STYLEMANAGER", &[]);
    for (at, kind) in KINDS.iter().enumerate() {
        send(&mut app, M::Kind(at));
        let was = state(&app).rows.len();
        send(&mut app, M::New);
        send(&mut app, M::New);
        assert_eq!(state(&app).rows.len(), was + 2, "{}", kind.title);
        send(&mut app, M::Apply);
        assert_eq!(state(&app).said, None, "{}", kind.title);
    }
}
