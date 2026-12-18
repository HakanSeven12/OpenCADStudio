use super::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::popup::cycle_popup::SelectionCycleMsg;
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

fn line(app: &mut OpenCADStudio, y: f64) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(10.0, y, 0.0))))
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    let mut handles: Vec<Handle> = app.tabs[app.active_tab].scene.session.selection_set.selected.iter().copied().collect();
    handles.sort_unstable_by_key(Handle::value);
    handles
}

/// The list box of a selection click over `handles`, as the click opens it.
fn open(app: &mut OpenCADStudio, handles: Vec<Handle>) {
    let i = app.active_tab;
    let set = &app.tabs[i].scene.session.selection_set;
    let first = handles[0];
    app.selection_ui.cycle_candidates = Some(crate::app::SelectionCycle {
        tab_id: app.tabs[i].id,
        point: iced::Point::ORIGIN,
        handles,
        modifiers: Some((false, false)),
        entity_pick: None,
        before: Some((set.selected.iter().copied().collect(), set.selected_order.clone())),
        live: None,
    });
    app.preview_cycle_pick(first);
}

#[test]
fn a_selection_click_list_picks_the_first_at_once_and_the_hovered_row_after() {
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.pick_add = true;
    let (kept, a, b) = (line(&mut app, 50.0), line(&mut app, 0.0), line(&mut app, 0.0));
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(kept, false);

    open(&mut app, vec![a, b]);
    assert_eq!(selected(&app), vec![kept, a], "the first candidate is picked when the list opens");

    let _ = app.update_root(Message::SelectionCycle(SelectionCycleMsg::Hover(Some(b))));
    assert_eq!(selected(&app), vec![kept, b], "the hovered row takes the first one's place");

    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Finalize));
    assert!(app.selection_ui.cycle_candidates.is_none(), "Enter closes the list");
    assert_eq!(selected(&app), vec![kept, b], "and keeps the pick");
}

#[test]
fn clicking_outside_the_list_keeps_the_first_candidate() {
    let mut app = OpenCADStudio::new_for_test();
    let (a, b) = (line(&mut app, 0.0), line(&mut app, 0.0));
    open(&mut app, vec![a, b]);
    let _ = app.update_root(Message::SelectionCycle(SelectionCycleMsg::Cancel));
    assert!(app.selection_ui.cycle_candidates.is_none());
    assert_eq!(selected(&app), vec![a]);
}
