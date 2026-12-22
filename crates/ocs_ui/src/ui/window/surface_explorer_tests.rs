//! The Surface Explorer pallet: what each selection allows, and its view.

use super::*;
use crate::scene::surface_explorer::Facts;

fn h(n: u64) -> Handle {
    Handle::new(n)
}

fn row(n: u64, name: &str, kind: Option<Kind>, role: Role, depth: usize, parent: Option<u64>, off: bool) -> Row {
    Row {
        handle: h(n),
        name: name.into(),
        kind,
        role,
        depth,
        parent: parent.map(h),
        off,
        facts: kind.map(|_| Facts { triangles: 200, area: 400.0, lowest: 9.0, highest: 10.0 }),
        standing: matches!(kind, Some(Kind::Composite(_))).then_some(Standing::UpToDate),
    }
}

/// Top (paste: Ground, Low, Pickup off), Low (lowest: Design, Dig) nested,
/// then the plain surfaces.
fn palette() -> SurfaceExplorerPalette {
    let paste = Some(Kind::Composite(Method::PasteInOrder));
    let lowest = Some(Kind::Composite(Method::Lowest));
    let tin = Some(Kind::Tin);
    let rows = vec![
        row(10, "Top", paste, Role::Surface, 0, None, false),
        row(1, "Ground", tin, Role::Source(0), 1, Some(10), false),
        row(11, "Low", lowest, Role::Source(1), 1, Some(10), false),
        row(2, "Design", tin, Role::Source(0), 2, Some(11), false),
        row(3, "Dig", tin, Role::Source(1), 2, Some(11), false),
        row(4, "Pickup", tin, Role::Source(2), 1, Some(10), true),
        row(1, "Ground", tin, Role::Surface, 0, None, false),
    ];
    let mut p = SurfaceExplorerPalette::default();
    let names = ["Design", "Dig", "Ground", "Low", "Pickup", "Top", "Spare"].map(String::from).to_vec();
    p.set_rows(7, 1, rows, names);
    p
}

fn select(p: &mut SurfaceExplorerPalette, k: usize) {
    p.update(SurfaceExplorerMsg::Select(k));
}

#[test]
fn a_source_moves_switches_and_is_removed_in_its_composite() {
    let mut p = palette();
    let top = h(10);
    select(&mut p, 2);
    assert_eq!(p.change(&SurfaceExplorerMsg::Up), Some(Change::Move { composite: top, n: 1, up: true }));
    assert_eq!(p.change(&SurfaceExplorerMsg::Down), Some(Change::Move { composite: top, n: 1, up: false }));
    assert_eq!(p.change(&SurfaceExplorerMsg::Remove), Some(Change::Remove { composite: top, n: 1 }));
    // The last of Top's three cannot go down; the first not up.
    select(&mut p, 5);
    assert_eq!(p.change(&SurfaceExplorerMsg::Down), None);
    select(&mut p, 1);
    assert_eq!(p.change(&SurfaceExplorerMsg::Up), None);
    // In the nested lowest: two sources.
    select(&mut p, 4);
    assert_eq!(p.change(&SurfaceExplorerMsg::Up), Some(Change::Move { composite: h(11), n: 1, up: true }));
    assert_eq!(p.change(&SurfaceExplorerMsg::Down), None);
    // The tick: Pickup is off, Dig on.
    assert_eq!(p.change(&SurfaceExplorerMsg::Toggle(5)), Some(Change::Switch { composite: top, n: 2, off: false }));
    assert_eq!(p.change(&SurfaceExplorerMsg::Toggle(4)), Some(Change::Switch { composite: h(11), n: 1, off: true }));
    // A plain surface at the top is nobody's source.
    select(&mut p, 6);
    for m in [SurfaceExplorerMsg::Up, SurfaceExplorerMsg::Down, SurfaceExplorerMsg::Remove, SurfaceExplorerMsg::Toggle(6), SurfaceExplorerMsg::Add] {
        assert_eq!(p.change(&m), None, "{m:?}");
    }
}

#[test]
fn add_goes_to_the_composite_selected_once() {
    let mut p = palette();
    select(&mut p, 3);
    assert_eq!(p.target(), Some(h(11)), "a source's composite");
    p.update(SurfaceExplorerMsg::Pick("Spare".into()));
    assert_eq!(p.change(&SurfaceExplorerMsg::Add), Some(Change::Add { composite: h(11), surface: "Spare".into() }));
    p.update(SurfaceExplorerMsg::Pick("Dig".into()));
    assert_eq!(p.change(&SurfaceExplorerMsg::Add), None, "already a source");
    select(&mut p, 2);
    assert_eq!(p.target(), Some(h(11)), "the composite itself");
    p.update(SurfaceExplorerMsg::Pick("Low".into()));
    assert_eq!(p.change(&SurfaceExplorerMsg::Add), None, "not into itself");
    select(&mut p, 0);
    p.update(SurfaceExplorerMsg::Pick("Pickup".into()));
    assert_eq!(p.change(&SurfaceExplorerMsg::Add), None, "listed, switched off");
}

/// The rows made again keep the surface selected where it still is; in
/// another tab nothing is selected.
#[test]
fn the_selection_follows_the_rows() {
    let mut p = palette();
    select(&mut p, 4);
    p.update(SurfaceExplorerMsg::Menu(4));
    let mut rows = p.rows.clone();
    rows.remove(1);
    p.set_rows(7, 2, rows.clone(), p.surfaces.clone());
    assert_eq!(p.selected, Some(3));
    assert_eq!(p.rows[3].name, "Dig");
    p.set_rows(8, 1, rows, Vec::new());
    assert_eq!((p.selected, p.menu, p.pick.clone()), (None, None, None));
}

fn chrome() -> crate::ui::dock::Chrome {
    crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false }
}

/// A hundred surfaces draw; a row's right-click menu shows its actions,
/// and a composite's Rebuild sends the action.
#[test]
fn the_list_and_its_menu_draw() {
    use iced_test::simulator::Simulator;
    let mut p = palette();
    let mut rows = p.rows.clone();
    rows.extend((0..100).map(|k| row(100 + k, &format!("Survey {k:03}"), Some(Kind::Tin), Role::Surface, 0, None, false)));
    p.set_rows(7, 3, rows, p.surfaces.clone());
    let mut ui = Simulator::with_size(iced::Settings::default(), (360.0, 900.0), view(&p, 7, 360.0, chrome()));
    assert!(ui.find("Pickup (off)").is_ok());
    assert!(ui.find(kind_text(Some(Kind::Composite(Method::Lowest)))).is_ok());
    assert!(ui.find("200 triangles, area 400.0, levels 9.000 to 10.000 · Up to date").is_ok());
    assert!(ui.find(crate::t!("Zoom to").as_ref()).is_err());
    drop(ui);
    p.update(SurfaceExplorerMsg::Menu(0));
    let mut ui = Simulator::with_size(iced::Settings::default(), (360.0, 900.0), view(&p, 7, 360.0, chrome()));
    ui.click(crate::t!("Rebuild").as_ref()).unwrap();
    assert!(ui.into_messages().any(|m| matches!(m, Message::SurfaceExplorer(SurfaceExplorerMsg::Act(0, Action::Rebuild)))));
    // Another tab's pallet shows nothing of this drawing.
    let mut ui = Simulator::with_size(iced::Settings::default(), (360.0, 900.0), view(&p, 8, 360.0, chrome()));
    assert!(ui.find("Pickup (off)").is_err());
}
