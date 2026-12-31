//! COUNT, COUNTAREA, COUNTTABLE and UPDATEFIELD: the line each hands to the
//! application, and the block listing.

use document::entities::{LwPolyline, LwVertex};
use document::types::Vector2;
use document::{EntityType, Handle};
use glam::DVec3;

use super::count_cmd::{CountCommand, CountTableCommand, UpdateFieldCommand};
use crate::command::{CadCommand, CmdResult, PickInjection, SelectionGathering};

fn line_of(result: CmdResult) -> String {
    match result {
        CmdResult::Dispatch(line) => line,
        _ => panic!("the command did not end with a line"),
    }
}

fn outline(points: &[[f64; 2]], closed: bool) -> EntityType {
    let mut outline = LwPolyline::new();
    outline.vertices = points.iter().map(|&[x, y]| LwVertex::new(Vector2::new(x, y))).collect();
    outline.is_closed = closed;
    EntityType::LwPolyline(outline)
}

#[test]
fn count_runs_over_a_window_for_the_picked_objects() {
    let mut command = CountCommand::new(false);
    let _ = command.on_point(DVec3::new(1.0, 2.0, 0.0));
    let preview = command.on_mouse_move(DVec3::new(4.0, 6.0, 0.0)).expect("the window");
    // The four corners and the first again.
    assert_eq!(preview.points.len(), 5);
    let _ = command.on_point(DVec3::new(4.5, 6.0, 0.0));
    assert!(command.is_selection_gathering());
    let _ = command.on_selection_complete(vec![Handle::new(0x1A), Handle::new(0x2B)]);
    assert_eq!(line_of(command.on_enter()), "_COUNTRUN R 1.0,2.0 4.5,6.0 T 1A,2B");
    // List all blocks forgets the picked objects.
    let listed = command.on_text_input("_List").expect("the option");
    assert_eq!(line_of(listed), "_COUNTRUN R 1.0,2.0 4.5,6.0 L");
}

#[test]
fn count_takes_its_area_from_a_keyword() {
    let mut command = CountCommand::new(false);
    assert!(matches!(command.on_text_input("Z"), Some(CmdResult::ReportError(_))));
    let _ = command.on_enter();
    assert_eq!(line_of(command.on_enter()), "_COUNTRUN C L");
    let mut command = CountCommand::new(true);
    assert_eq!(line_of(command.on_text_input("_e").unwrap()), "_COUNTAREASET E");
    assert_eq!(line_of(CountCommand::with_area("C").on_enter()), "_COUNTRUN C L");
}

#[test]
fn a_polygonal_area_needs_three_points() {
    let mut command = CountCommand::new(true);
    let _ = command.on_text_input("P");
    let _ = command.on_point(DVec3::ZERO);
    let _ = command.on_point(DVec3::new(5.0, 0.0, 0.0));
    assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
    let _ = command.on_point(DVec3::new(5.0, 2.5, 0.0));
    assert_eq!(line_of(command.on_enter()), "_COUNTAREASET P 0.0,0.0 5.0,0.0 5.0,2.5");
}

#[test]
fn an_object_area_is_a_closed_outline_that_does_not_cross_itself() {
    let pick = |entity: Option<EntityType>| {
        let mut command = CountCommand::new(true);
        let _ = command.on_text_input("O");
        assert!(command.needs_entity_pick());
        if let Some(entity) = entity {
            command.inject_picked_entity(entity);
        }
        command.on_entity_pick(Handle::new(0x2F), DVec3::ZERO)
    };
    let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let bow_tie = [[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]];
    assert_eq!(line_of(pick(Some(outline(&square, true)))), "_COUNTAREASET O 2F");
    for refused in [Some(outline(&square, false)), Some(outline(&bow_tie, true)), None] {
        assert!(matches!(pick(refused), CmdResult::CancelWithMessage(_)));
    }
}

fn table() -> CountTableCommand {
    let blocks = ["Door", "_Dot", "10mm", "chair", "-dash"].map(String::from).to_vec();
    CountTableCommand::new(blocks, [2, 3, 4])
}

#[test]
fn a_count_table_lists_the_named_blocks_at_the_point() {
    let at = DVec3::new(1.0, 2.5, 0.0);
    let mut command = table();
    let _ = command.on_text_input("door, CHAIR");
    assert!(matches!(command.on_enter(), CmdResult::ReportError(_)), "a point is needed");
    assert_eq!(line_of(command.on_point(at)), "_COUNTTABLEPLACE 1.0,2.5,0.0 Door|chair");
    let mut all = table();
    let _ = all.on_enter();
    assert_eq!(line_of(all.on_point(at)), "_COUNTTABLEPLACE 1.0,2.5,0.0 ");
    let mut placing = CountTableCommand::placing(vec!["Door".into()]);
    assert_eq!(line_of(placing.on_point(at)), "_COUNTTABLEPLACE 1.0,2.5,0.0 Door");
    assert!(matches!(
        table().on_text_input("Door,Window"),
        Some(CmdResult::CancelWithMessage(message)) if message.contains("Window")
    ));
}

/// The quoted names of a listing, in order.
fn listed(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

#[test]
fn the_block_listing_is_sorted_filtered_and_counted() {
    let mut command = table();
    let _ = command.on_text_input("?");
    let Some(CmdResult::Measurement(text)) = command.on_text_input("") else {
        panic!("a short list fits one page");
    };
    assert_eq!(listed(&text), ["_Dot", "-dash", "10mm", "chair", "Door"]);
    let counts: Vec<&str> = text.lines().last().unwrap().split_whitespace().collect();
    assert_eq!(counts, ["5", "2", "3", "4"]);

    let mut command = table();
    let _ = command.on_text_input("?");
    let Some(CmdResult::Measurement(text)) = command.on_text_input("d*,ch*") else {
        panic!("a short list fits one page");
    };
    assert_eq!(listed(&text), ["chair", "Door"]);
}

#[test]
fn a_long_block_listing_waits_for_enter_after_each_page() {
    let blocks: Vec<String> = (0..30).map(|index| format!("B{index:02}")).collect();
    let mut command = CountTableCommand::new(blocks.clone(), [0; 3]);
    let _ = command.on_text_input("?");
    let Some(CmdResult::ReportMeasurement(first)) = command.on_text_input("*") else {
        panic!("30 blocks need a second page");
    };
    let CmdResult::Measurement(second) = command.on_enter() else {
        panic!("the second page is the last");
    };
    // The page has 22 lines: an empty one, the title and 20 blocks.
    assert_eq!(first.lines().count(), 22);
    assert_eq!(listed(&first), blocks[..20]);
    assert_eq!(listed(&second), blocks[20..]);
}

#[test]
fn updatefield_runs_on_the_selection_even_when_it_is_empty() {
    let mut command = UpdateFieldCommand::new();
    assert_eq!(line_of(command.on_enter()), "_UPDATEFIELDRUN ");
    let _ = command.on_selection_complete(vec![Handle::new(0xAB), Handle::new(3)]);
    assert_eq!(line_of(command.on_enter()), "_UPDATEFIELDRUN AB,3");
}
