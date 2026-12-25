use crate::app::{ArrowKey, OpenCADStudio};
use crate::command::CmdResult;
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::message::Message;
use crate::ui::window::quick_profile::QuickProfileMsg;
use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};
use document::Handle;

const E0: f64 = 500_000.0;
const N0: f64 = 6_900_000.0;

/// A new drawing with a plane surface (20 at E0, N0, rising 1 % east) and an
/// alignment of 100 east from (E0, N0) with a station equation: raw 55
/// reads 1000.
fn app() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let v: Vec<Vector3> = [(-50.0, -50.0), (150.0, -50.0), (150.0, 50.0), (-50.0, 50.0)].iter().map(|&(x, y)| Vector3::new(E0 + x, N0 + y, 20.0 + 0.01 * x)).collect();
    c3d::add_tin_surface_from_triangles(doc, "Ground", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    let al = c3d::add_alignment(doc, "AL-1", &[Vector2::new(E0, N0), Vector2::new(E0 + 100.0, N0)], None).unwrap();
    c3d::add_station_equations(doc, al, &[(55.0, 1000.0, true)]).unwrap();
    app.tabs[i].dirty = false;
    (app, i, al)
}

fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    (tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect(), tab.history.undo_stack.len(), tab.dirty)
}

/// QUICKPROFILE, Across, the alignment picked at `at` (local metres).
fn across(app: &mut OpenCADStudio, i: usize, al: Handle, at: [f64; 2]) {
    let _ = app.dispatch_command("QUICKPROFILE");
    let command = app.tabs[i].active_cmd.as_mut().expect("QUICKPROFILE runs");
    assert!(matches!(command.on_text_input("A"), Some(CmdResult::NeedPoint)));
    let result = command.on_entity_pick(al, glam::DVec3::new(E0 + at[0], N0 + at[1], 0.0));
    let _ = app.apply_cmd_result(result);
}

/// Sends `m` and runs what it starts (the clouds' and IFC objects' cuts).
fn send(app: &mut OpenCADStudio, m: QuickProfileMsg) {
    let task = app.update(Message::QuickProfile(m));
    app.drive_headless_task(task).expect("the message");
}

/// Where the cross section in front stands: raw chainage and station.
fn at(app: &OpenCADStudio, i: usize) -> (f64, f64) {
    let a = app.palettes.quick_profile.profile(app.tabs[i].id).expect("a section").section.across.clone().expect("across");
    (a.chainage, a.station)
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
}

#[test]
fn across_opens_square_to_the_alignment_at_the_nearest_step() {
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    let before = drawing(&app, i);
    across(&mut app, i, al, [23.0, 4.0]);
    assert!(app.dock_panel_visible(PanelId::QuickProfile));
    assert!(near(at(&app, i), (20.0, 20.0)), "{:?}", at(&app, i));
    let section = app.palettes.quick_profile.profile(app.tabs[i].id).unwrap().section.clone();
    // 10 left (north) to 10 right (south), across the plane at 20.2.
    assert_eq!(section.path, vec![[E0 + 20.0, N0 + 10.0], [E0 + 20.0, N0 - 10.0]]);
    let run: Vec<[f64; 2]> = section.surfaces[0].runs.iter().flatten().copied().collect();
    assert!(run.iter().all(|p| (p[1] - 20.2).abs() < 1e-6), "{run:?}");
    // The section line is drawn over the plan.
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());
    // Keep makes nothing of a cross section.
    assert_eq!(section.alignment, None);
    send(&mut app, QuickProfileMsg::Keep);
    assert!(app.tabs[i].active_cmd.is_none(), "Keep asked for a view");
    assert_eq!(drawing(&app, i), before, "the drawing changed");
}

#[test]
fn the_buttons_step_by_the_interval_through_the_station_equation_and_stop_at_the_ends() {
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    let before = drawing(&app, i);
    across(&mut app, i, al, [41.0, 0.0]);
    assert!(near(at(&app, i), (40.0, 40.0)));
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (50.0, 50.0)));
    // The equation: raw 55 reads 1000, the round station after it 1010.
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (55.0, 1000.0)), "{:?}", at(&app, i));
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (65.0, 1010.0)), "{:?}", at(&app, i));
    send(&mut app, QuickProfileMsg::Step(false));
    send(&mut app, QuickProfileMsg::Step(false));
    assert!(near(at(&app, i), (50.0, 50.0)));
    // A typed station goes there; one off the alignment is said and stays.
    send(&mut app, QuickProfileMsg::StationTyped("1+040".into()));
    send(&mut app, QuickProfileMsg::StationGo);
    assert!(near(at(&app, i), (95.0, 1040.0)), "{:?}", at(&app, i));
    send(&mut app, QuickProfileMsg::StationTyped("5000".into()));
    send(&mut app, QuickProfileMsg::StationGo);
    assert!(near(at(&app, i), (95.0, 1040.0)));
    // The end, and nothing past it.
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (100.0, 1045.0)), "{:?}", at(&app, i));
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (100.0, 1045.0)));
    // A new width cuts the same chainage again.
    send(&mut app, QuickProfileMsg::LeftWidth("4".into()));
    let section = &app.palettes.quick_profile.profile(app.tabs[i].id).unwrap().section;
    assert!((section.length - 14.0).abs() < 1e-9 && near(at(&app, i), (100.0, 1045.0)));
    assert_eq!(drawing(&app, i), before, "the drawing changed");
}

#[test]
fn the_arrows_step_only_while_the_pallet_has_the_keys() {
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    across(&mut app, i, al, [20.0, 0.0]);
    let arrow = |app: &mut OpenCADStudio, direction: ArrowKey| {
        let shortcut = format!("{direction:?}").to_ascii_uppercase();
        let _ = app.update(Message::ArrowKeyPressed { direction, shortcut, extend_selection: false });
    };
    // The pallet not pressed: the arrows are the drawing's.
    arrow(&mut app, ArrowKey::Right);
    assert!(near(at(&app, i), (20.0, 20.0)));
    let _ = app.update(Message::Dock(DockMsg::PanelPressed(PanelId::QuickProfile)));
    arrow(&mut app, ArrowKey::Right);
    assert!(near(at(&app, i), (30.0, 30.0)));
    arrow(&mut app, ArrowKey::Up);
    assert!(near(at(&app, i), (40.0, 40.0)));
    arrow(&mut app, ArrowKey::Left);
    arrow(&mut app, ArrowKey::Down);
    assert!(near(at(&app, i), (20.0, 20.0)));
    // A command running keeps its arrows.
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[i].active_cmd.is_some());
    arrow(&mut app, ArrowKey::Right);
    assert!(near(at(&app, i), (20.0, 20.0)));
}

#[test]
fn an_erased_alignment_is_said_and_the_section_stays() {
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    across(&mut app, i, al, [20.0, 0.0]);
    app.tabs[i].scene.session.document.remove_entity(al);
    send(&mut app, QuickProfileMsg::Step(true));
    assert!(near(at(&app, i), (20.0, 20.0)));
    // Picking something else Across is refused the same way.
    let surface = app.tabs[i].scene.session.document.entities().next().unwrap().common().handle;
    let profiles = app.palettes.quick_profile.profiles.len();
    across(&mut app, i, surface, [0.0, 0.0]);
    assert_eq!(app.palettes.quick_profile.profiles.len(), profiles);
}

#[test]
fn a_step_cuts_the_ifc_objects_again() {
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    across(&mut app, i, al, [20.0, 0.0]);
    send(&mut app, QuickProfileMsg::Bodies);
    let job = app.palettes.quick_profile.profile(app.tabs[i].id).unwrap().bodies.job;
    send(&mut app, QuickProfileMsg::Step(true));
    let bodies = &app.palettes.quick_profile.profile(app.tabs[i].id).unwrap().bodies;
    assert!(bodies.job > job, "a new cut for the new step");
    assert!(matches!(bodies.state, crate::ui::window::quick_profile::BodyState::Done(_)), "{:?}", bodies.state);
    crate::modules::civil::quick_profile_bodies::release();
}

/// A press of Right as the main window gives it: taken by a text box being
/// typed in (the chainage, a width), it never steps; else it does.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_arrow_typed_in_a_box_does_not_step() {
    use iced::event::Status;
    use iced::keyboard::{key::NativeCode, key::Named, key::Physical, Event, Key, Location, Modifiers};
    let _lock = crate::headless_ui_lock();
    let (mut app, i, al) = app();
    across(&mut app, i, al, [20.0, 0.0]);
    let _ = app.update(Message::Dock(DockMsg::PanelPressed(PanelId::QuickProfile)));
    let right = || iced::Event::Keyboard(Event::KeyPressed { key: Key::Named(Named::ArrowRight), modified_key: Key::Named(Named::ArrowRight), physical_key: Physical::Unidentified(NativeCode::Unidentified), location: Location::Standard, modifiers: Modifiers::empty(), text: None, repeat: false });
    let window = iced::window::Id::unique();
    if let Some(m) = crate::app::view::window_event_with_context(right(), Status::Captured, window, true) {
        assert!(!matches!(m, Message::ArrowKeyPressed { .. }), "a box keeps its arrows");
        let _ = app.update(m);
    }
    assert!(near(at(&app, i), (20.0, 20.0)));
    let m = crate::app::view::window_event_with_context(right(), Status::Ignored, window, true).expect("the key");
    let _ = app.update(m);
    assert!(near(at(&app, i), (30.0, 30.0)));
}
