//! SURFACEEXPLORER carried out, at survey coordinates
//! (E 500 000 / N 6 900 000).

use super::*;
use crate::app::commands::surface_explorer::change_line;
use crate::scene::composite_surface::{self as composite, Method};
use crate::scene::surface_explorer::{Kind, Role};
use crate::ui::dock::PanelId;
use crate::ui::messages::{HistoryMsg, TabMsg};
use crate::ui::window::surface_explorer::{Action, Change, SurfaceExplorerMsg};
use document::classes::aec::civil as c3d;
use document::types::Vector3;
use document::Handle;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

/// A level TIN surface at `z` over the local square `(x0, y0)`-`(x1, y1)`.
fn square(app: &mut OpenCADStudio, name: &str, (x0, y0): (f64, f64), (x1, y1): (f64, f64), z: f64) -> Handle {
    let v: Vec<Vector3> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().map(|&(x, y)| Vector3::new(E + x, N + y, z)).collect();
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    let h = c3d::add_tin_surface_from_triangles(doc, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    app.tabs[app.active_tab].scene.bump_entities(&[(h, crate::scene::ChangeKind::Added)]);
    h
}

fn handle(app: &OpenCADStudio, name: &str) -> Option<Handle> {
    super::surfaces::surfaces(&app.tabs[app.active_tab].scene.session.document)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, h)| Handle::new(h))
}

fn send(app: &mut OpenCADStudio, m: SurfaceExplorerMsg) {
    let _ = app.update(Message::SurfaceExplorer(m));
}

/// The panel's rows as indented names, "(off)" after a source switched off.
fn outline(app: &OpenCADStudio) -> Vec<String> {
    app.palettes
        .surface_explorer
        .rows
        .iter()
        .map(|r| {
            let name = if r.kind.is_none() { "(deleted)" } else { r.name.as_str() };
            format!("{}{name}{}", "  ".repeat(r.depth), if r.off { " (off)" } else { "" })
        })
        .collect()
}

fn row_of(app: &OpenCADStudio, name: &str, depth: usize) -> usize {
    let rows = &app.palettes.surface_explorer.rows;
    rows.iter().position(|r| r.name == name && r.depth == depth).unwrap_or_else(|| panic!("{name} at {depth}"))
}

/// Ground, a design and a dig; Low the lowest of design and dig, Top
/// Ground with Low pasted over it (a composite nested in a composite).
fn job(app: &mut OpenCADStudio) {
    square(app, "Ground", (0.0, 0.0), (40.0, 40.0), 10.0);
    square(app, "Design", (5.0, 5.0), (25.0, 25.0), 9.5);
    square(app, "Dig", (20.0, 20.0), (30.0, 30.0), 9.0);
    let _ = app.run_command_line(r#"CREATECOMPOSITESURFACE NAME "Low" METHOD LOWEST SOURCE "Design" SOURCE "Dig""#);
    let _ = app.run_command_line(r#"CREATECOMPOSITESURFACE NAME "Top" METHOD PASTE SOURCE "Ground" SOURCE "Low""#);
    assert!(handle(app, "Top").is_some());
}

fn open(app: &mut OpenCADStudio) {
    let _ = app.run_command_line("SURFACEEXPLORER");
}

/// The command opens the panel on the drawing's surfaces, the nested
/// composite under its composite, each with its numbers.
#[test]
fn the_command_opens_the_panel_on_every_surface() {
    let mut app = app();
    job(&mut app);
    open(&mut app);
    assert!(app.dock_panel_visible(PanelId::SurfaceExplorer));
    assert_eq!(
        outline(&app),
        ["Design", "Dig", "Ground", "Low", "  Design", "  Dig", "Top", "  Ground", "  Low", "    Design", "    Dig"]
    );
    let rows = &app.palettes.surface_explorer.rows;
    let top = &rows[row_of(&app, "Top", 0)];
    assert_eq!(top.kind, Some(Kind::Composite(Method::PasteInOrder)));
    assert_eq!(top.standing, Some(composite::Standing::UpToDate));
    let ground = &rows[row_of(&app, "Ground", 0)];
    let facts = ground.facts.expect("numbers");
    assert_eq!((facts.triangles, facts.area.round(), facts.lowest, facts.highest), (2, 1600.0, 10.0, 10.0));
    assert_eq!(rows[row_of(&app, "Low", 1)].role, Role::Source(1));
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::SurfaceExplorer)));
    assert!(!app.dock_panel_visible(PanelId::SurfaceExplorer));
}

/// Each change in the panel is one CREATECOMPOSITESURFACE EDIT line and one
/// undo step: moving, switching off and on, removing and adding.
#[test]
fn each_change_is_one_undo_step() {
    let mut app = app();
    job(&mut app);
    square(&mut app, "Pickup", (0.0, 0.0), (5.0, 5.0), 11.0);
    open(&mut app);
    let low = handle(&app, "Low").unwrap();
    let dig = handle(&app, "Dig").unwrap();
    let sources = |app: &OpenCADStudio| {
        let c = composite::composite_of(&app.tabs[app.active_tab].scene.session.document, low).unwrap();
        (c.sources.len(), c.off.clone())
    };
    let k = row_of(&app, "Dig", 1);
    send(&mut app, SurfaceExplorerMsg::Toggle(k));
    assert_eq!(sources(&app), (2, vec![dig]));
    assert_eq!(outline(&app)[row_of(&app, "Dig", 1)], "  Dig (off)");
    assert_eq!(outline(&app)[row_of(&app, "Dig", 2)], "    Dig (off)", "nested under Top too");
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(sources(&app), (2, vec![]), "one UNDO switches it on again");

    let k = row_of(&app, "Dig", 1);
    send(&mut app, SurfaceExplorerMsg::Select(k));
    send(&mut app, SurfaceExplorerMsg::Up);
    assert_eq!(&outline(&app)[3..6], ["Low", "  Dig", "  Design"]);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(&outline(&app)[3..6], ["Low", "  Design", "  Dig"]);

    let k = row_of(&app, "Low", 0);
    send(&mut app, SurfaceExplorerMsg::Select(k));
    send(&mut app, SurfaceExplorerMsg::Pick("Pickup".into()));
    send(&mut app, SurfaceExplorerMsg::Add);
    assert_eq!(sources(&app).0, 3);
    let k = row_of(&app, "Pickup", 1);
    send(&mut app, SurfaceExplorerMsg::Select(k));
    send(&mut app, SurfaceExplorerMsg::Remove);
    assert_eq!(sources(&app).0, 2);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(sources(&app).0, 3, "one UNDO puts the removed one back");
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(sources(&app).0, 2, "and one more takes the added one out");
    assert!(handle(&app, "Low").is_some(), "the composite stays");
}

/// Ctrl+Up after a click in the list moves the source; Up alone moves the
/// selection.
#[test]
fn ctrl_up_moves_the_source() {
    let mut app = app();
    job(&mut app);
    open(&mut app);
    let k = row_of(&app, "Dig", 1);
    send(&mut app, SurfaceExplorerMsg::Select(k));
    let _ = app.update(Message::ArrowKeyPressed { direction: crate::ui::messages::ArrowKey::Up, shortcut: "Up".into(), extend_selection: false });
    assert_eq!(app.palettes.surface_explorer.selected, Some(k - 1));
    assert_eq!(&outline(&app)[3..6], ["Low", "  Design", "  Dig"], "Up alone changes nothing");
    let _ = app.update(Message::ArrowKeyPressed { direction: crate::ui::messages::ArrowKey::Down, shortcut: "Ctrl+Down".into(), extend_selection: false });
    assert_eq!(&outline(&app)[3..6], ["Low", "  Dig", "  Design"]);
}

/// A source deleted while the panel is open: the composite is made again
/// without it and the panel shows that at once.
#[test]
fn a_source_deleted_while_the_panel_is_open() {
    let mut app = app();
    job(&mut app);
    open(&mut app);
    let design = handle(&app, "Design").unwrap();
    app.tabs[app.active_tab].scene.select_entity(design, false);
    let _ = app.run_command_line("ERASE");
    let _ = app.update(Message::Noop);
    assert_eq!(outline(&app), ["Dig", "Ground", "Low", "  Dig", "Top", "  Ground", "  Low", "    Dig"]);
    // One UNDO brings the design back, and the composites with it.
    let _ = app.update(Message::History(HistoryMsg::Undo));
    let _ = app.update(Message::Noop);
    assert_eq!(
        outline(&app),
        ["Design", "Dig", "Ground", "Low", "  Design", "  Dig", "Top", "  Ground", "  Low", "    Design", "    Dig"]
    );
}

/// The right-click menu: Rebuild makes the composite again as one undo
/// step, Select and Properties select it, Edit opens its palette.
#[test]
fn the_menu_acts_on_its_surface() {
    let mut app = app();
    job(&mut app);
    open(&mut app);
    let top = handle(&app, "Top").unwrap();
    let k = row_of(&app, "Top", 0);
    send(&mut app, SurfaceExplorerMsg::Menu(k));
    assert_eq!(app.palettes.surface_explorer.menu, Some(k));
    let doc = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(
        change_line(doc, &Change::Switch { composite: top, n: 0, off: true }).as_deref(),
        Some(r#"CREATECOMPOSITESURFACE EDIT "Top" METHOD PASTE OFF "Ground" SOURCE "Low""#)
    );
    let undo_before = app.tabs[app.active_tab].history.undo_stack.len();
    send(&mut app, SurfaceExplorerMsg::Act(k, Action::Rebuild));
    assert_eq!(app.palettes.surface_explorer.menu, None);
    assert_eq!(app.tabs[app.active_tab].history.undo_stack.len(), undo_before + 1);
    send(&mut app, SurfaceExplorerMsg::Act(k, Action::Select));
    assert_eq!(app.tabs[app.active_tab].scene.selected_handles_in_order(), vec![top]);
    send(&mut app, SurfaceExplorerMsg::Act(k, Action::Properties));
    assert!(app.dock_panel_visible(PanelId::Properties));
    send(&mut app, SurfaceExplorerMsg::Act(k, Action::Edit));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::CompositeSurface));
    send(&mut app, SurfaceExplorerMsg::Act(k, Action::ZoomTo));
}

/// The panel follows the drawing tab in front.
#[test]
fn the_panel_follows_the_drawing_tab() {
    let mut app = app();
    job(&mut app);
    open(&mut app);
    let first = app.active_tab;
    assert_eq!(outline(&app).len(), 11);
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let _ = app.update(Message::Tab(TabMsg::Switch(second)));
    assert!(outline(&app).is_empty(), "the other drawing has no surfaces");
    square(&mut app, "Other", (0.0, 0.0), (10.0, 10.0), 1.0);
    let _ = app.update(Message::Noop);
    assert_eq!(outline(&app), ["Other"]);
    let _ = app.update(Message::Tab(TabMsg::Switch(first)));
    assert_eq!(outline(&app).len(), 11, "back to the first");
}

/// A hundred surfaces list quickly, and an edit counts only what changed.
#[test]
fn a_hundred_surfaces() {
    let mut app = app();
    for k in 0..100 {
        let x = (k % 10) as f64 * 50.0;
        let y = (k / 10) as f64 * 50.0;
        square(&mut app, &format!("Survey {k:03}"), (x, y), (x + 40.0, y + 40.0), k as f64);
    }
    let started = std::time::Instant::now();
    open(&mut app);
    assert_eq!(outline(&app).len(), 100);
    let tab = app.tabs[app.active_tab].id;
    assert_eq!(app.palettes.surface_facts[&tab].worked_out, 100);
    square(&mut app, "Survey 100", (600.0, 0.0), (640.0, 40.0), 1.0);
    let _ = app.update(Message::Noop);
    assert_eq!(outline(&app).len(), 101);
    assert_eq!(app.palettes.surface_facts[&tab].worked_out, 101, "only the new one worked out");
    assert!(started.elapsed().as_secs_f64() < 5.0, "{:?}", started.elapsed());
}

