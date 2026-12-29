use crate::app::OpenCADStudio;
use document::entities::{Insert, PolyfaceFace, PolyfaceMesh, PolyfaceVertex, Viewport};
use document::types::Vector3;
use document::{EntityType, Handle};

fn plate(side: f64) -> EntityType {
    let mut mesh = PolyfaceMesh::new();
    for (x, y) in [(0.0, 0.0), (side, 0.0), (side, side), (0.0, side)] {
        mesh.add_vertex(PolyfaceVertex::new(Vector3::new(x, y, 0.0)));
    }
    mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
    EntityType::PolyfaceMesh(Box::new(mesh))
}

fn insert(block: &str, x: f64, y: f64) -> EntityType {
    EntityType::Insert(Box::new(Insert::new(block, Vector3::new(x, y, 0.0))))
}

/// A base and three bolts, shown by the one viewport of a layout.
fn assembly() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.define_block_from_owned_entities(vec![plate(40.0)], "BASE", glam::DVec3::ZERO).unwrap();
    scene.define_block_from_owned_entities(vec![plate(5.0)], "BOLT", glam::DVec3::ZERO).unwrap();
    let members = vec![insert("BASE", 0.0, 0.0), insert("BOLT", 50.0, 0.0), insert("BOLT", 60.0, 0.0), insert("BOLT", 70.0, 0.0)];
    scene.define_block_from_owned_entities(members, "TOP", glam::DVec3::ZERO).unwrap();
    scene.add_entity(insert("TOP", 0.0, 0.0));
    let layout = scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name != "Model" => Some(layout.name.clone()),
            _ => None,
        })
        .unwrap();
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(150.0, 100.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_center = Vector3::new(35.0, 20.0, 0.0);
    viewport.view_height = 100.0;
    let handle = scene.session.document.add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &layout).unwrap();
    scene.session.current_layout = layout;
    scene.populate_meshes_from_document();
    (app, i, handle)
}

fn found<T>(app: &OpenCADStudio, i: usize, pick: impl Fn(&EntityType) -> Option<T>) -> Vec<T> {
    app.tabs[i].scene.session.document.entities().filter_map(pick).collect()
}

fn tables(app: &OpenCADStudio, i: usize) -> Vec<document::entities::Table> {
    found(app, i, |e| match e {
        EntityType::Table(table) => Some((**table).clone()),
        _ => None,
    })
}

fn balloons(app: &OpenCADStudio, i: usize) -> Vec<document::entities::MultiLeader> {
    found(app, i, |e| match e {
        EntityType::MultiLeader(leader) => Some((**leader).clone()),
        _ => None,
    })
}

#[test]
fn the_list_has_each_part_once_with_its_quantity() {
    let (mut app, i, viewport) = assembly();
    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let table = tables(&app, i).remove(0);
    let row = |r: usize| (0..3).map(|c| table.cell_text(r, c).unwrap_or_default().to_string()).collect::<Vec<_>>();
    assert_eq!(table.rows.len(), 3);
    assert_eq!(row(1), ["1", "BASE", "1"]);
    assert_eq!(row(2), ["2", "BOLT", "3"]);
}

#[test]
fn running_the_list_again_updates_its_table_in_place() {
    let (mut app, i, viewport) = assembly();
    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let _ = app.dispatch_command("PARTSLIST");
    let after = tables(&app, i);
    assert_eq!(after.len(), 1);
    assert_eq!((after[0].insertion_point.x, after[0].insertion_point.y), (10.0, 200.0));
}

#[test]
fn balloons_carry_the_lists_numbers_and_point_at_their_parts() {
    let (mut app, i, _) = assembly();
    let _ = app.dispatch_command("AUTOBALLOON");
    // Again: the first ones are replaced.
    let _ = app.dispatch_command("AUTOBALLOON");
    let made = balloons(&app, i);
    assert_eq!(made.len(), 2);
    let base = made.iter().find(|ml| ml.block_attributes[0].text == "1").expect("item 1");
    assert!(made.iter().any(|ml| ml.block_attributes[0].text == "2"));
    // The base spans the sheet's x 115 to 155, y 80 to 120.
    let tip = base.context.leader_roots[0].lines[0].points[0];
    assert!(tip.x > 116.0 && tip.x < 154.0 && tip.y > 81.0 && tip.y < 119.0, "{tip:?}");
    let centre = base.context.block_content_location;
    // The circle is clear of the base and of the row of bolts, x 165 to 190, y 80 to 85.
    let clear = |x: [f64; 2], y: [f64; 2]| {
        let gap = [(x[0] - centre.x).max(centre.x - x[1]).max(0.0), (y[0] - centre.y).max(centre.y - y[1]).max(0.0)];
        gap[0].hypot(gap[1]) > 2.5
    };
    assert!(clear([115.0, 155.0], [80.0, 120.0]) && clear([165.0, 190.0], [80.0, 85.0]), "{centre:?}");
}

#[test]
fn the_model_tab_has_no_viewport_to_list() {
    let (mut app, i, _) = assembly();
    app.tabs[i].scene.session.current_layout = "Model".into();
    let _ = app.dispatch_command("PARTSLIST");
    let _ = app.dispatch_command("AUTOBALLOON");
    assert!(tables(&app, i).is_empty() && balloons(&app, i).is_empty());
}

#[test]
fn the_window_changes_the_table_and_the_balloons_together() {
    use crate::ui::window::parts_list::PartsListMsg as M;
    let (mut app, i, viewport) = assembly();
    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let _ = app.dispatch_command("AUTOBALLOON");
    let places = |app: &OpenCADStudio| {
        balloons(app, i).iter().map(|ml| (ml.block_attributes[0].text.clone(), ml.context.block_content_location)).collect::<Vec<_>>()
    };
    let edit = |app: &mut OpenCADStudio, messages: Vec<M>| {
        let _ = app.dispatch_command("PARTSLISTEDIT");
        for message in messages {
            let _ = app.on_parts_list(message);
        }
        let _ = app.on_parts_list(M::Apply);
        assert!(app.active_modal.is_none());
    };
    let cells = |app: &OpenCADStudio| {
        let table = tables(app, i).remove(0);
        (1..table.rows.len())
            .map(|r| (0..3).map(|c| table.cell_text(r, c).unwrap_or_default().to_string()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    let before = places(&app);
    edit(&mut app, vec![M::Name(1, "Hex bolt".into()), M::Item(1, "7".into()), M::Select(1), M::MoveUp]);
    assert_eq!(cells(&app), [["7", "Hex bolt", "3"], ["1", "BASE", "1"]]);
    let after = places(&app);
    for (text, at) in &before {
        let text = if text == "2" { "7" } else { text };
        assert!(after.contains(&(text.to_string(), *at)), "{after:?}");
    }
    // Both commands keep what was set.
    let _ = app.dispatch_command("PARTSLIST");
    let _ = app.dispatch_command("AUTOBALLOON");
    assert_eq!(cells(&app), [["7", "Hex bolt", "3"], ["1", "BASE", "1"]]);
    assert!(places(&app).iter().any(|(text, _)| text == "7"));

    edit(&mut app, vec![M::Show(1, false)]);
    assert_eq!(cells(&app), [["7", "Hex bolt", "3"]]);
    assert_eq!(places(&app).len(), 1);
    // One undo step takes both back, and what was set.
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!((cells(&app).len(), places(&app).len()), (2, 2));
    assert!(super::read_edits(&app, i, viewport).iter().all(|row| row.shown));

    edit(&mut app, vec![M::Reset]);
    assert_eq!(cells(&app), [["1", "BASE", "1"], ["2", "BOLT", "3"]]);
    assert!(super::read_edits(&app, i, viewport).is_empty());
}

#[test]
fn a_balloons_circle_moves_and_its_arrow_stays() {
    use crate::entities::object::GripApply;
    let (mut app, i, _) = assembly();
    let _ = app.dispatch_command("AUTOBALLOON");
    let mut balloon = balloons(&app, i).remove(0);
    let tip = balloon.context.leader_roots[0].lines[0].points[0];
    let grip = crate::entities::multileader::grips(&balloon).last().unwrap().id;
    let doc = app.tabs[i].scene.session.document.clone();
    let middle = |ml: &document::entities::MultiLeader| {
        let at = crate::entities::multileader::block_content_insert(&doc, ml).unwrap().insert_point;
        (at.x, at.y)
    };
    for x in [tip.x + 30.0, tip.x - 30.0, tip.x + 30.0] {
        let to = glam::DVec3::new(x, tip.y + 8.0, 0.0);
        crate::entities::multileader::apply_grip(&mut balloon, grip, GripApply::Absolute(to));
        let root = &balloon.context.leader_roots[0];
        assert_eq!(root.lines[0].points[0], tip);
        assert_eq!(root.lines[0].points.len(), 1);
        let end = root.connection_point;
        let at = middle(&balloon);
        assert!((at.0 - x).abs() < 1e-6 && (at.1 - to.y).abs() < 1e-6, "{at:?} for {to}");
        // The leader ends on the side facing its arrow.
        assert!((end.x - x) * (tip.x - x) > 0.0 && (end.y - to.y).abs() < 1e-9, "{end:?} for {to}");
    }
}

/// What is set for a large assembly is more than extended data can hold, and
/// is still there in a file read again.
#[test]
fn what_is_set_for_a_large_assembly_survives_a_save() {
    let (mut app, i, viewport) = assembly();
    let rows: Vec<super::Row> = (0..2_000u64)
        .map(|k| super::Row {
            block: Handle::new(0x10_0000 + k),
            block_name: String::new(),
            item: (k + 1).to_string(),
            name: format!("Hexagon head bolt M8 x {k}"),
            quantity: 0,
            shown: k % 2 == 0,
            assembly: false,
            inside: None,
            same: Vec::new(),
        })
        .collect();
    super::write_edits(&mut app, i, viewport, &rows, &Default::default());
    assert_eq!(super::read_edits(&app, i, viewport), rows);
    let document = app.tabs[i].document_for_save();
    let bytes = crate::io::save_to_bytes(&document, "dwg", document.version).expect("saved");
    let read = crate::io::load_bytes("parts.dwg", bytes).expect("read again");
    let j = app.active_tab;
    app.tabs[j].scene.session.document = read;
    assert_eq!(super::read_edits(&app, j, viewport).len(), rows.len());
}

/// Of several viewports, a table names its own when it is picked.
#[test]
fn a_picked_table_stands_for_its_viewport() {
    let (mut app, i, viewport) = assembly();
    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let table = tables(&app, i).remove(0).common.handle;
    let _ = app.dispatch_command(&format!("_PARTSLISTFOR PARTSLISTEDIT {:X}", table.value()));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::PartsList));
}

/// A frame of two brackets and a bolt; each bracket is a base and two sets of a
/// bolt and a washer.
fn nested() -> (OpenCADStudio, usize, Handle) {
    let (mut app, i, viewport) = assembly();
    let scene = &mut app.tabs[i].scene;
    let mut block = |name: &str, members: Vec<EntityType>| {
        scene.define_block_from_owned_entities(members, name, glam::DVec3::ZERO).unwrap();
    };
    block("WASHER", vec![plate(3.0)]);
    block("BOLT SET", vec![insert("BOLT", 0.0, 0.0), insert("WASHER", 6.0, 0.0)]);
    block("BRACKET", vec![insert("BASE", 0.0, 0.0), insert("BOLT SET", 0.0, 45.0), insert("BOLT SET", 15.0, 45.0)]);
    block("FRAME", vec![insert("BRACKET", 0.0, 0.0), insert("BRACKET", 45.0, 0.0), insert("BOLT", 30.0, -10.0)]);
    let old: Vec<Handle> = scene
        .session
        .document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(insert) if insert.block_name == "TOP"))
        .map(|e| e.common().handle)
        .collect();
    scene.erase_entities(&old);
    scene.session.current_layout = "Model".into();
    scene.add_entity(insert("FRAME", 0.0, 0.0));
    scene.session.current_layout = "Layout1".into();
    scene.populate_meshes_from_document();
    (app, i, viewport)
}

fn listed(app: &OpenCADStudio, i: usize) -> Vec<Vec<String>> {
    let table = tables(app, i).remove(0);
    (1..table.rows.len())
        .map(|r| (0..3).map(|c| table.cell_text(r, c).unwrap_or_default().to_string()).collect())
        .collect()
}

fn numbers(app: &OpenCADStudio, i: usize) -> Vec<String> {
    let mut all: Vec<_> = balloons(app, i).iter().map(|ml| ml.block_attributes[0].text.clone()).collect();
    all.sort();
    all
}

/// The bolt comes in three blocks, one of them drawn elsewhere in its block;
/// a fourth of that name is larger, and a fifth is of the same shape only.
#[test]
fn the_same_part_in_several_blocks_is_one_item() {
    let (mut app, i, viewport) = assembly();
    let scene = &mut app.tabs[i].scene;
    let mut moved = plate(5.0);
    if let EntityType::PolyfaceMesh(mesh) = &mut moved {
        for vertex in &mut mesh.vertices {
            vertex.location.x += 8.0;
        }
    }
    for (name, solid) in [("BOLT_1", plate(5.0)), ("BOLT_2", moved), ("BOLT_3", plate(6.0)), ("PIN", plate(5.0))] {
        scene.define_block_from_owned_entities(vec![solid], name, glam::DVec3::ZERO).unwrap();
    }
    let members = vec![
        insert("BASE", 0.0, 0.0),
        insert("BOLT", 50.0, 0.0),
        insert("BOLT", 60.0, 0.0),
        insert("BOLT_1", 50.0, 30.0),
        insert("BOLT_2", 52.0, 45.0),
        insert("BOLT_3", 70.0, 0.0),
        insert("PIN", 70.0, 30.0),
    ];
    scene.define_block_from_owned_entities(members, "TOP2", glam::DVec3::ZERO).unwrap();
    let old: Vec<Handle> = scene
        .session
        .document
        .entities()
        .filter(|e| matches!(e, EntityType::Insert(insert) if insert.block_name == "TOP"))
        .map(|e| e.common().handle)
        .collect();
    scene.erase_entities(&old);
    scene.session.current_layout = "Model".into();
    scene.add_entity(insert("TOP2", 0.0, 0.0));
    scene.session.current_layout = "Layout1".into();
    scene.populate_meshes_from_document();

    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let table = [["1", "BASE", "1"], ["2", "BOLT", "4"], ["3", "BOLT_3", "1"], ["4", "PIN", "1"]];
    assert_eq!(listed(&app, i), table);
    // Each of the three blocks has its balloon, with the one number.
    let _ = app.dispatch_command("AUTOBALLOON");
    assert_eq!(numbers(&app, i), ["1", "2", "2", "2", "3", "4"]);

    // They change together, and none is made twice.
    use crate::ui::window::parts_list::PartsListMsg as M;
    let _ = app.dispatch_command("PARTSLISTEDIT");
    let _ = app.on_parts_list(M::Item(1, "7".into()));
    let _ = app.on_parts_list(M::Apply);
    assert_eq!(numbers(&app, i), ["1", "3", "4", "7", "7", "7"]);
}

#[test]
fn the_level_is_asked_with_the_point_and_kept() {
    use crate::app::Message;
    use crate::ui::command_line::CommandLineMsg;
    let (mut app, i, viewport) = nested();
    let type_in = |app: &mut OpenCADStudio, text: &str| {
        let _ = app.update(Message::CommandInput(text.to_string()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    };
    for text in ["PARTSLIST", "L", "1", "10,200"] {
        type_in(&mut app, text);
    }
    assert_eq!(listed(&app, i), [["1", "BRACKET", "2"], ["2", "BOLT", "1"]]);
    assert_eq!(super::read_detail(&app, i, viewport).level, Some(1));
    // The balloons are of the same items, and running the list again keeps them.
    let _ = app.dispatch_command("AUTOBALLOON");
    assert_eq!(numbers(&app, i), ["1", "2"]);
    let _ = app.dispatch_command("PARTSLIST");
    assert_eq!(listed(&app, i).len(), 2);
}

#[test]
fn the_window_takes_assemblies_apart_and_puts_them_together() {
    use crate::ui::window::parts_list::PartsListMsg as M;
    let (mut app, i, viewport) = nested();
    super::place_table(&mut app, i, viewport, [10.0, 200.0, 0.0], &[]);
    let _ = app.dispatch_command("AUTOBALLOON");
    let all = [["1", "BASE", "2"], ["2", "BOLT", "5"], ["3", "WASHER", "4"]];
    assert_eq!(listed(&app, i), all);
    let edit = |app: &mut OpenCADStudio, messages: Vec<M>| {
        let _ = app.dispatch_command("PARTSLISTEDIT");
        for message in messages {
            let _ = app.on_parts_list(message);
        }
        let _ = app.on_parts_list(M::Apply);
    };
    edit(&mut app, vec![M::Name(1, "Hex bolt".into()), M::Level(Some(2))]);
    assert_eq!(listed(&app, i), [["1", "BASE", "2"], ["2", "BOLT SET", "4"], ["3", "Hex bolt", "1"]]);
    assert_eq!(numbers(&app, i), ["1", "2", "3"]);
    // One undo step takes the level, the table and the balloons back.
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(listed(&app, i), all);
    assert_eq!(super::read_detail(&app, i, viewport), Default::default());

    // Level 1, with the bracket alone taken apart: its bolt sets stay whole.
    edit(&mut app, vec![M::Level(Some(1)), M::Select(0), M::OpenAssembly]);
    assert_eq!(listed(&app, i), [["1", "BASE", "2"], ["2", "BOLT SET", "4"], ["3", "BOLT", "1"]]);
    // Put together again from one of its parts.
    edit(&mut app, vec![M::Select(0), M::CloseAssembly]);
    assert_eq!(listed(&app, i), [["1", "BRACKET", "2"], ["2", "BOLT", "1"]]);
    assert_eq!(numbers(&app, i), ["1", "2"]);
    edit(&mut app, vec![M::Reset]);
    assert_eq!(listed(&app, i), all);
    assert_eq!(super::read_detail(&app, i, viewport), Default::default());
}

#[test]
fn the_level_survives_a_save() {
    let (mut app, i, viewport) = nested();
    let mut detail = crate::scene::parts::Detail { level: Some(1), own: Vec::new() };
    let set = app.tabs[i].scene.session.document.block_records.get("BOLT SET").unwrap().handle;
    detail.set(set, true);
    super::write_edits(&mut app, i, viewport, &[], &detail);
    let document = app.tabs[i].document_for_save();
    for kind in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&document, kind, document.version).expect("saved");
        let read = crate::io::load_bytes(&format!("parts.{kind}"), bytes).expect("read again");
        app.tabs[i].scene.session.document = read;
        assert_eq!(super::read_detail(&app, i, viewport), detail, "{kind}");
        assert!(super::read_edits(&app, i, viewport).is_empty(), "{kind}");
    }
}
