//! The Selection Sets palette's "Show hidden and locked": what it reveals,
//! when the reveal ends, and that it never reaches a plot or the drawing.

use crate::app::{Message, OpenCADStudio};
use crate::scene::Scene;
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

/// `count` lines in the current space; line `n` runs from (0, 5n) to (10, 5n).
fn add_lines(app: &mut OpenCADStudio, count: usize) -> Vec<Handle> {
    let i = app.active_tab;
    (0..count)
        .map(|row| {
            let y = row as f64 * 5.0;
            app.tabs[i]
                .scene
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(10.0, y, 0.0),
                )))
        })
        .collect()
}

/// Put `handles` on a new layer `name` with the flags `flags` sets.
fn on_layer(
    app: &mut OpenCADStudio,
    handles: &[Handle],
    name: &str,
    flags: impl FnOnce(&mut document::tables::Layer),
) {
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let mut layer = document::tables::Layer::new(name);
    flags(&mut layer);
    let _ = scene.session.document.layers.add(layer);
    for &handle in handles {
        scene
            .session
            .document
            .get_entity_mut(handle)
            .unwrap()
            .common_mut()
            .layer = name.to_string();
    }
    scene.bump_geometry();
}

/// A solid square hatch from (0, 0) to (10, 10) in the current space.
fn add_hatch(app: &mut OpenCADStudio) -> Handle {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, LineEdge};
    use document::types::Vector2;
    let mut path = BoundaryPath::new();
    for (a, b) in [
        ([0.0, 0.0], [10.0, 0.0]),
        ([10.0, 0.0], [10.0, 10.0]),
        ([10.0, 10.0], [0.0, 10.0]),
        ([0.0, 10.0], [0.0, 0.0]),
    ] {
        path.add_edge(BoundaryEdge::Line(LineEdge {
            start: Vector2::new(a[0], a[1]),
            end: Vector2::new(b[0], b[1]),
        }));
    }
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(path);
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Hatch(Box::new(hatch)))
}

/// The handles a plot of the active tab draws: wires, hatch fills and images.
fn plotted(app: &OpenCADStudio) -> Vec<Handle> {
    let scene = &app.tabs[app.active_tab].scene;
    let content = crate::app::update::file::plot::plot_scene_content(scene, false, None);
    let mut handles: Vec<Handle> = content
        .wires
        .iter()
        .filter_map(|plot| Scene::handle_from_wire_name(&plot.wire.name))
        .collect();
    handles.extend(content.hatches.iter().filter_map(|hatch| hatch.entity));
    handles.extend(content.images.iter().filter_map(|image| image.image.entity));
    handles
}

#[test]
fn a_plot_leaves_out_the_revealed_hidden_members() {
    let mut app = new_app();
    let i = app.active_tab;
    let lines = add_lines(&mut app, 2);
    let hatch = add_hatch(&mut app);
    on_layer(&mut app, &[lines[0], hatch], "FROZEN", |l| {
        l.flags.frozen = true
    });
    on_layer(&mut app, &lines[1..], "LOCKED", |l| l.flags.locked = true);
    app.tabs[i].scene.set_revealed(&[lines[0], lines[1], hatch]);
    let _ = app.update(Message::Noop);
    let model = plotted(&app);
    assert!(
        !model.contains(&lines[0]) && !model.contains(&hatch),
        "{model:?}"
    );
    assert!(
        model.contains(&lines[1]),
        "a locked member plots as it always does"
    );

    let scene = &mut app.tabs[i].scene;
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let paper = add_lines(&mut app, 1);
    on_layer(&mut app, &paper, "PAPER-OFF", |l| l.flags.off = true);
    app.tabs[i].scene.set_revealed(&paper);
    let _ = app.update(Message::Noop);
    assert!(
        app.tabs[i]
            .scene
            .entity_wires()
            .iter()
            .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(paper[0])),
        "the revealed sheet line draws on screen"
    );
    let sheet = plotted(&app);
    assert!(!sheet.contains(&paper[0]), "{sheet:?}");
}

use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
use crate::ui::messages::HistoryMsg;

fn send(app: &mut OpenCADStudio, msg: Msg) {
    let _ = app.update(Message::NamedSelections(msg));
}

fn hex(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|handle| format!("{:X}", handle.value()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn save(app: &mut OpenCADStudio, name: &str, handles: &[Handle]) {
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE {name} {}", hex(handles)));
}

fn pick(app: &mut OpenCADStudio, name: &str) {
    send(
        app,
        Msg::Pick {
            name: name.to_string(),
            add: false,
        },
    );
}

fn drawn(app: &OpenCADStudio, handle: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .entity_wires()
        .iter()
        .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
}

fn revealed(app: &OpenCADStudio) -> Vec<Handle> {
    let mut handles: Vec<Handle> = app.tabs[app.active_tab]
        .scene
        .session
        .visibility
        .revealed
        .iter()
        .copied()
        .collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    let mut handles: Vec<Handle> = app.tabs[app.active_tab]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

/// Three lines: 0 on a frozen layer, 1 on a locked layer, 2 plain; set A
/// holds all three; the palette is open with A picked and the box on.
fn revealed_set() -> (OpenCADStudio, Vec<Handle>) {
    let mut app = new_app();
    let lines = add_lines(&mut app, 3);
    on_layer(&mut app, &lines[..1], "FROZEN", |l| l.flags.frozen = true);
    on_layer(&mut app, &lines[1..2], "LOCKED", |l| l.flags.locked = true);
    save(&mut app, "A", &lines);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    (app, lines)
}

#[test]
fn the_check_box_reveals_the_picked_set_and_clearing_it_hides_them_again() {
    let (mut app, lines) = revealed_set();
    assert_eq!(revealed(&app), lines);
    assert!(drawn(&app, lines[0]));
    assert!(!app.tabs[app.active_tab].scene.is_layer_locked(lines[1]));
    send(&mut app, Msg::ShowHidden(false));
    assert!(revealed(&app).is_empty());
    assert!(!drawn(&app, lines[0]));
    assert!(app.tabs[app.active_tab].scene.is_layer_locked(lines[1]));
}

#[test]
fn a_click_with_the_check_box_on_selects_the_hidden_and_locked_members_too() {
    let mut app = new_app();
    app.set_pick_locked(false);
    let lines = add_lines(&mut app, 3);
    on_layer(&mut app, &lines[..1], "FROZEN", |l| l.flags.frozen = true);
    on_layer(&mut app, &lines[1..2], "LOCKED", |l| l.flags.locked = true);
    save(&mut app, "A", &lines);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    assert_eq!(selected(&app), lines[2..].to_vec(), "the box is off");
    send(&mut app, Msg::ShowHidden(true));
    pick(&mut app, "A");
    assert_eq!(selected(&app), lines);
    let document = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"].clone();
    let grips = app.automation_op(
        &serde_json::json!({"protocol":1,"op":"grips","request_id":"g1","document_id":document})
            .to_string(),
    );
    let mut rows: Vec<i64> = grips["grips"]
        .as_array()
        .unwrap_or_else(|| panic!("{grips}"))
        .iter()
        .filter_map(|grip| grip["point"][1].as_f64())
        .map(|y| y.round() as i64)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(rows, vec![0, 5, 10], "a grip on each member: {grips}");
}

#[test]
fn a_click_on_another_set_reveals_that_set_in_place_of_the_last() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    on_layer(&mut app, &lines, "FROZEN", |l| l.flags.frozen = true);
    save(&mut app, "A", &lines[..1]);
    save(&mut app, "B", &lines[1..]);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    send(&mut app, Msg::ShowHidden(true));
    pick(&mut app, "A");
    assert_eq!(revealed(&app), lines[..1].to_vec());
    pick(&mut app, "B");
    assert_eq!(revealed(&app), lines[1..].to_vec());
    assert!(!drawn(&app, lines[0]) && drawn(&app, lines[1]));
}

#[test]
fn the_reveal_ends_when_the_palette_closes_or_the_set_is_deleted() {
    let (mut app, lines) = revealed_set();
    let _ = app.dispatch_command("NAMEDSELCLOSE");
    assert!(revealed(&app).is_empty(), "NAMEDSELCLOSE");

    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    assert_eq!(revealed(&app), lines);
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(
        crate::ui::dock::PanelId::NamedSelections,
    )));
    assert!(revealed(&app).is_empty(), "the dock's close");

    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    send(&mut app, Msg::Delete);
    assert!(revealed(&app).is_empty(), "Delete");

    save(&mut app, "B", &lines);
    pick(&mut app, "B");
    assert_eq!(revealed(&app), lines);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(revealed(&app).is_empty(), "an undo removed the set");
    assert!(!drawn(&app, lines[0]));
}

#[test]
fn a_tab_switch_ends_the_old_tabs_reveal() {
    let (mut app, lines) = revealed_set();
    let first = app.active_tab;
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(second)));
    assert!(app.tabs[first].scene.session.visibility.revealed.is_empty());
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(first)));
    assert!(
        !app.palettes.named_selections.show_hidden,
        "a drawing change clears the box"
    );
    assert!(
        revealed(&app).is_empty(),
        "nothing is picked in the first tab now"
    );
    send(&mut app, Msg::ShowHidden(true));
    pick(&mut app, "A");
    assert_eq!(revealed(&app), lines);
}

#[test]
fn the_check_box_is_off_when_the_palette_opens() {
    let (mut app, _) = revealed_set();
    assert!(app.palettes.named_selections.show_hidden);
    let _ = app.dispatch_command("NAMEDSELCLOSE");
    let _ = app.dispatch_command("NAMEDSELOPEN");
    assert!(!app.palettes.named_selections.show_hidden);
}

#[test]
fn erase_removes_a_revealed_member_on_a_locked_layer_and_not_a_non_member() {
    let mut app = new_app();
    let i = app.active_tab;
    let lines = add_lines(&mut app, 2);
    on_layer(&mut app, &lines, "LOCKED", |l| l.flags.locked = true);
    save(&mut app, "A", &lines[..1]);
    let erase_both = |app: &mut OpenCADStudio| {
        app.tabs[i].scene.select_entity(lines[0], true);
        app.tabs[i].scene.select_entity(lines[1], false);
        let _ = app.run_command_line("ERASE");
    };
    erase_both(&mut app);
    assert!(app.tabs[i]
        .scene
        .session
        .document
        .get_entity(lines[0])
        .is_some());
    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    erase_both(&mut app);
    let doc = &app.tabs[i].scene.session.document;
    assert!(
        doc.get_entity(lines[0]).is_none(),
        "the revealed member is erased"
    );
    assert!(
        doc.get_entity(lines[1]).is_some(),
        "the non-member stays locked"
    );
}

#[test]
fn an_edited_member_hides_again_when_the_check_box_is_cleared() {
    use crate::command::StepInput;
    use glam::DVec3;
    let mut app = new_app();
    let i = app.active_tab;
    let lines = add_lines(&mut app, 2);
    on_layer(&mut app, &lines[..1], "FROZEN", |l| l.flags.frozen = true);
    save(&mut app, "A", &lines[..1]);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    send(&mut app, Msg::ShowHidden(true));
    pick(&mut app, "A");
    assert_eq!(selected(&app), lines[..1].to_vec());
    let undo_before = app.tabs[i].history.undo_stack.len();
    let _ = app.run_command_line("MOVE");
    let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 0.0, 0.0)));
    let start_x =
        |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(lines[0]) {
            Some(EntityType::Line(line)) => line.start.x,
            _ => panic!("a line"),
        };
    assert_eq!(start_x(&app), 100.0);
    assert_eq!(
        app.tabs[i].history.undo_stack.len(),
        undo_before + 1,
        "the move only"
    );
    send(&mut app, Msg::ShowHidden(false));
    assert!(
        !drawn(&app, lines[0]),
        "hidden again where the move left it"
    );
    assert_eq!(start_x(&app), 100.0);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(start_x(&app), 0.0);
    assert!(revealed(&app).is_empty() && !drawn(&app, lines[0]));
}

#[test]
fn a_space_switch_reveals_only_the_members_in_the_current_space() {
    let mut app = new_app();
    let i = app.active_tab;
    let model = add_lines(&mut app, 1);
    let scene = &mut app.tabs[i].scene;
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let paper = add_lines(&mut app, 1);
    on_layer(&mut app, &[model[0], paper[0]], "FROZEN", |l| {
        l.flags.frozen = true
    });
    app.tabs[i].scene.set_current_layout("Model".to_string());
    save(&mut app, "A", &[model[0], paper[0]]);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    send(&mut app, Msg::ShowHidden(true));
    pick(&mut app, "A");
    assert_eq!(revealed(&app), model);
    app.tabs[i].scene.set_current_layout("Sheet".to_string());
    let _ = app.update(Message::Noop);
    assert_eq!(revealed(&app), paper);
    app.tabs[i].scene.set_current_layout("Model".to_string());
    let _ = app.update(Message::Noop);
    assert_eq!(revealed(&app), model);
}

#[test]
fn the_reveal_does_not_mark_the_drawing_modified() {
    let mut app = new_app();
    let i = app.active_tab;
    let lines = add_lines(&mut app, 1);
    on_layer(&mut app, &lines, "FROZEN", |l| l.flags.frozen = true);
    save(&mut app, "A", &lines);
    app.tabs[i].dirty = false;
    let undo_before = app.tabs[i].history.undo_stack.len();
    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    assert_eq!(revealed(&app), lines);
    send(&mut app, Msg::ShowHidden(false));
    assert!(!app.tabs[i].dirty);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
}

fn chrome() -> crate::ui::dock::Chrome {
    crate::ui::dock::Chrome {
        auto_collapse: false,
        floating: false,
        title_hovered: false,
    }
}

fn messages_of_a_click(app: &OpenCADStudio, label: &str) -> Vec<Message> {
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    ui.click(label).expect(label);
    ui.into_messages().collect()
}

fn shows(app: &OpenCADStudio, text: &str) -> bool {
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    ui.find(text).is_ok()
}

#[test]
fn the_check_box_shows_its_state_and_sends_show_hidden() {
    let mut app = new_app();
    let _ = app.dispatch_command("NAMEDSELOPEN");
    let toggles = |app: &OpenCADStudio| {
        messages_of_a_click(app, "Show hidden and locked")
            .into_iter()
            .filter_map(|message| match message {
                Message::NamedSelections(Msg::ShowHidden(on)) => Some(on),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(toggles(&app), vec![true], "off: a click turns it on");
    send(&mut app, Msg::ShowHidden(true));
    assert_eq!(toggles(&app), vec![false], "on: a click turns it off");
}

#[test]
fn the_status_line_counts_no_revealed_member() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 3);
    app.set_pick_locked(false);
    on_layer(&mut app, &lines[..1], "FROZEN", |l| l.flags.frozen = true);
    on_layer(&mut app, &lines[1..2], "LOCKED", |l| l.flags.locked = true);
    save(&mut app, "A", &lines);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    pick(&mut app, "A");
    let _ = app.update(Message::Noop);
    assert!(shows(&app, "2 of 3 members cannot be picked now"));
    send(&mut app, Msg::ShowHidden(true));
    let _ = app.update(Message::Noop);
    assert!(!shows(&app, "2 of 3 members cannot be picked now"));
    assert!(!shows(&app, "1 of 3 members cannot be picked now"));
}

#[test]
fn a_plot_leaves_out_the_fills_of_revealed_hidden_block_references() {
    use document::entities::Insert;
    let mut app = new_app();
    let i = app.active_tab;
    let fill = add_hatch(&mut app);
    let hatch = app.tabs[i]
        .scene
        .session
        .document
        .get_entity(fill)
        .cloned()
        .unwrap();
    app.tabs[i].scene.erase_entities(&[fill]);
    app.tabs[i]
        .scene
        .define_block_raw("FILLED", Vector3::new(0.0, 0.0, 0.0), vec![hatch]);
    let place = |app: &mut OpenCADStudio, x: f64| {
        app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "FILLED",
            Vector3::new(x, 0.0, 0.0),
        ))))
    };
    let frozen = place(&mut app, 20.0);
    let hidden = place(&mut app, 40.0);
    on_layer(&mut app, &[frozen], "FROZEN", |l| l.flags.frozen = true);
    app.tabs[i].scene.select_entity(hidden, true);
    app.tabs[i].scene.hide_selected();
    let plotted_fills = |app: &OpenCADStudio| {
        let scene = &app.tabs[app.active_tab].scene;
        crate::app::update::file::plot::plot_scene_content(scene, false, None)
            .hatches
            .len()
    };
    let before = plotted_fills(&app);
    app.tabs[i].scene.set_revealed(&[frozen, hidden]);
    let _ = app.update(Message::Noop);
    assert_eq!(
        plotted_fills(&app),
        before,
        "no fill of a revealed reference plots"
    );
    let _plain = place(&mut app, 0.0);
    let _ = app.update(Message::Noop);
    assert!(
        plotted_fills(&app) > before,
        "a plain reference's fill plots"
    );
}

#[test]
fn a_click_on_a_set_that_is_gone_keeps_the_pick_and_its_reveal() {
    let (mut app, lines) = revealed_set();
    pick(&mut app, "GHOST");
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("A"));
    assert_eq!(revealed(&app), lines);
}

#[test]
fn a_tab_switch_does_not_carry_the_pick_to_a_set_of_the_same_name() {
    let (mut app, _) = revealed_set();
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let scene = &mut app.tabs[second].scene;
    let line = scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let mut layer = document::tables::Layer::new("FROZEN");
    layer.flags.frozen = true;
    let _ = scene.session.document.layers.add(layer);
    scene
        .session
        .document
        .get_entity_mut(line)
        .unwrap()
        .common_mut()
        .layer = "FROZEN".to_string();
    scene.save_named_selection("A", &[line]);
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(second)));
    assert!(
        revealed(&app).is_empty(),
        "set A of this drawing was never picked"
    );
    assert_eq!(app.palettes.named_selections.picked, None);
}

#[test]
fn a_revealed_member_on_a_locked_layer_passes_the_locked_edit_check() {
    let (mut app, lines) = revealed_set();
    let i = app.active_tab;
    assert!(
        !app.reject_locked_edit(i, lines[1]),
        "double-click, grip values, attributes"
    );
    send(&mut app, Msg::ShowHidden(false));
    assert!(app.reject_locked_edit(i, lines[1]));
}

#[test]
fn opening_the_palette_again_keeps_the_box_and_the_reveal_in_step() {
    let (mut app, lines) = revealed_set();
    let _ = app.dispatch_command("NAMEDSELOPEN");
    assert!(app.palettes.named_selections.show_hidden, "the box stays on");
    assert_eq!(revealed(&app), lines);
}

#[test]
fn a_plot_leaves_out_revealed_members_that_hideobjects_hides() {
    use document::entities::Viewport;
    let mut app = new_app();
    let i = app.active_tab;
    let hatch = add_hatch(&mut app);
    app.tabs[i].scene.select_entity(hatch, true);
    app.tabs[i].scene.hide_selected();
    app.tabs[i].scene.set_revealed(&[hatch]);
    let _ = app.update(Message::Noop);
    let hatches = |app: &OpenCADStudio| {
        let scene = &app.tabs[app.active_tab].scene;
        crate::app::update::file::plot::plot_scene_content(scene, false, None)
            .hatches
            .iter()
            .filter_map(|hatch| hatch.entity)
            .collect::<Vec<_>>()
    };
    assert!(!hatches(&app).contains(&hatch), "model space");

    let scene = &mut app.tabs[i].scene;
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(50.0, 50.0, 0.0);
    viewport.width = 80.0;
    viewport.height = 80.0;
    viewport.view_target = Vector3::new(5.0, 5.0, 0.0);
    viewport.view_height = 40.0;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene.set_revealed(&[hatch]);
    let _ = app.update(Message::Noop);
    assert!(!hatches(&app).contains(&hatch), "through a layout viewport");
    app.tabs[i].scene.end_isolation();
    app.tabs[i].scene.set_revealed(&[]);
    let _ = app.update(Message::Noop);
    assert!(
        hatches(&app).contains(&hatch),
        "control: it plots when shown"
    );
}
