//! A named view keeps the name of the UCS it was saved with.

use crate::app::OpenCADStudio;
use document::Handle;

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

/// A drawing with the named UCS "Site", which is current.
fn app() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    run(&mut app, "UCS ORIGIN 10,20,0");
    run(&mut app, "UCS SAVE Site");
    let site = app.tabs[i].scene.session.document.ucss.get("Site").expect("the UCS").handle;
    assert!(!site.is_null());
    (app, i, site)
}

fn view_ucs(app: &OpenCADStudio, i: usize, name: &str) -> Handle {
    app.tabs[i].scene.session.document.views.get(name).expect("the view").named_ucs_handle
}

#[test]
fn a_saved_view_names_its_ucs_and_brings_it_back() {
    let (mut app, i, site) = app();
    run(&mut app, "VIEW SAVE V");
    assert_eq!(view_ucs(&app, i, "V"), site);
    run(&mut app, "UCS W");
    run(&mut app, "VIEW RESTORE V");
    let ucs = app.tabs[i].active_ucs.as_ref().expect("the UCS of the view");
    assert_eq!((ucs.name.as_str(), ucs.handle), ("Site", site));
    assert_eq!(app.tabs[i].scene.session.document.header.model_space_ucs_name, "Site");
}

#[test]
fn a_moved_ucs_is_no_longer_the_named_one() {
    let (mut app, i, _) = app();
    run(&mut app, "UCS ORIGIN 5,0,0");
    assert!(app.tabs[i].active_ucs.as_ref().unwrap().handle.is_null());
    run(&mut app, "VIEW SAVE V");
    assert!(view_ucs(&app, i, "V").is_null());
}

#[test]
fn a_deleted_ucs_leaves_no_reference_in_a_view() {
    let (mut app, i, _) = app();
    run(&mut app, "VIEW SAVE V");
    run(&mut app, "UCS DELETE Site");
    assert!(view_ucs(&app, i, "V").is_null());
}

/// A sheet stores its UCS like the model: World replaces a turned one.
#[test]
fn a_sheet_taken_back_to_the_world_ucs_stays_there() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    run(&mut app, "LAYOUT SET Layout1");
    assert_eq!(app.tabs[i].scene.session.current_layout, "Layout1");
    for (line, turned) in [("UCS Z 30", true), ("UCS W", false)] {
        run(&mut app, line);
        run(&mut app, "LAYOUT SET Model");
        run(&mut app, "LAYOUT SET Layout1");
        assert_eq!(app.tabs[i].active_ucs.is_some(), turned, "after {line:?}");
    }
    app.undo_active_tab();
    assert!(app.tabs[i].active_ucs.is_some(), "one step back to the turned UCS");
}

/// UCS Previous steps back through the UCSs of the layout it is used in.
#[test]
fn the_previous_ucs_comes_back() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let origin = |app: &OpenCADStudio| app.tabs[i].active_ucs.as_ref().map(|u| (u.origin.x, u.origin.y));
    run(&mut app, "UCS ORIGIN 10,20,0");
    run(&mut app, "UCS SAVE Site");
    run(&mut app, "UCS ORIGIN 5,0,0");
    assert_eq!(origin(&app), Some((15.0, 20.0)));
    run(&mut app, "LAYOUT SET Layout1");
    run(&mut app, "UCS P");
    assert_eq!(origin(&app), None, "nothing to go back to on the sheet");
    run(&mut app, "UCS ORIGIN 1,1,0");
    run(&mut app, "UCS ORIGIN 1,1,0");
    run(&mut app, "UCS ORIGIN 0,0,0"); // no change, no step
    run(&mut app, "UCS P");
    assert_eq!(origin(&app), Some((1.0, 1.0)));
    run(&mut app, "LAYOUT SET Model");
    run(&mut app, "UCS P");
    assert_eq!(origin(&app), Some((10.0, 20.0)));
    assert_eq!(app.tabs[i].active_ucs.as_ref().unwrap().name, "Site");
    run(&mut app, "UCS P");
    assert_eq!(origin(&app), None);
    run(&mut app, "UCS P");
    assert_eq!(origin(&app), None);
}
