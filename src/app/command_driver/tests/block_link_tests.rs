//! The objects of a block go with one another: a leader with its text, an
//! associative hatch with its boundary.

use super::super::*;
use document::EntityType;

/// The leader with its text and the hatch with its circle in `block`.
fn parts(app: &OpenCADStudio, block: &str) -> Vec<EntityType> {
    app.tabs[app.active_tab].scene.session.document.entities_in_block(block).cloned().collect()
}

fn check(parts: &[EntityType], what: &str) {
    let handle = |wanted: fn(&EntityType) -> bool| {
        let found: Vec<_> = parts.iter().filter(|part| wanted(part)).collect();
        assert_eq!(found.len(), 1, "{what}: {parts:?}");
        found[0].common().handle
    };
    let text = handle(|part| matches!(part, EntityType::MText(_)));
    let circle = handle(|part| matches!(part, EntityType::Circle(_)));
    handle(|part| matches!(part, EntityType::Leader(_)));
    handle(|part| matches!(part, EntityType::Hatch(_)));
    for part in parts {
        match part {
            EntityType::Leader(leader) => assert_eq!(leader.annotation_handle, text, "{what}"),
            EntityType::Hatch(hatch) => {
                assert!(hatch.is_associative, "{what}");
                assert_eq!(hatch.paths[0].boundary_handles, [circle], "{what}");
            }
            _ => {}
        }
    }
}

/// A drawing with a leader, its text, a circle and its hatch.
fn linked() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("CIRCLE 30,0 5");
    let _ = app.run_command_line(r#"-HATCH S ALL "" """#);
    let _ = app.run_command_line(r#"LEADER 0,0 5,5 10,5 "" abc """#);
    check(&parts(&app, "*Model_Space"), "as drawn");
    app
}

#[test]
fn a_block_keeps_a_leader_with_its_text_and_a_hatch_with_its_boundary() {
    let mut app = linked();
    let _ = app.run_command_line(r#"-BLOCK b 0,0 ALL """#);
    check(&parts(&app, "b"), "block");
    let left = parts(&app, "*Model_Space");
    assert!(matches!(left.as_slice(), [EntityType::Insert(_)]), "{left:?}");
}

#[test]
fn erasing_an_exploded_block_leaves_the_definition_whole() {
    let mut app = linked();
    let _ = app.run_command_line(r#"-BLOCK b 0,0 ALL """#);
    let _ = app.run_command_line(r#"EXPLODE ALL """#);
    check(&parts(&app, "*Model_Space"), "exploded");
    let _ = app.run_command_line(r#"ERASE ALL """#);
    assert!(parts(&app, "*Model_Space").is_empty());
    check(&parts(&app, "b"), "block");
}

#[test]
fn an_array_keeps_a_leader_with_its_text_and_a_hatch_with_its_boundary() {
    let mut app = linked();
    let _ = app.run_command_line(r#"ARRAYRECT ALL "" 2 1 50 50 """#);
    let document = &app.tabs[app.active_tab].scene.session.document;
    let sources: Vec<String> = document
        .block_records
        .iter()
        .map(|record| record.name.clone())
        .filter(|name| parts(&app, name).iter().any(|part| matches!(part, EntityType::MText(_))))
        .collect();
    let [source] = sources.as_slice() else { panic!("{sources:?}") };
    check(&parts(&app, source), "array");
}

#[test]
fn erasing_copied_objects_leaves_the_block_pasted_from_them_whole() {
    let mut app = linked();
    let _ = app.run_command_line(r#"SELECT ALL """#);
    let _ = app.run_command_line("COPYBASE 0,0");
    let _ = app.run_command_line("PASTEBLOCK 60,60");
    check(&parts(&app, "Block1"), "pasted");
    let _ = app.run_command_line(r#"ERASE ALL """#);
    check(&parts(&app, "Block1"), "after erasing");
}
