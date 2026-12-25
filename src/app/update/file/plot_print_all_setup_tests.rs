//! Print All plots each layout with its own page setup or with a named page
//! setup chosen for it, row by row or for every selected layout at once, and
//! can write the chosen setups into the layouts.

use super::*;
use crate::ui::window::print_all::{PrintMsg, SetupChoice};

const SETUP: &str = "A3 test";

/// An app with two paper layouts and a named page setup on ISO A3: the
/// first layout's page setup with the paper changed.
fn app_with_a3_setup() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_layout("Layout2")
        .expect("a second layout can be added");
    let mut setup = app.tabs[i]
        .scene
        .session
        .plot_settings_for("Layout1")
        .expect("Layout1 has a page setup");
    let a3 = crate::io::paper_catalog::catalog()
        .iter()
        .find(|paper| paper.label == "ISO A3")
        .expect("the catalogue has ISO A3");
    let (width, height) = a3.portrait_mm();
    setup.paper_size = a3.canonical.to_string();
    setup.paper_width = width;
    setup.paper_height = height;
    app.tabs[i].scene.page_setup_save(SETUP, setup);
    app
}

fn open_print_all(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Print(PrintMsg::AllOpen));
}

fn edit(app: &mut OpenCADStudio, msg: PrintMsg) {
    let _ = app.update(Message::Print(msg));
}

/// The long side of each page, in millimetres.
fn long_sides(pages: &[crate::output::pdf_export::PdfPageInput]) -> Vec<f64> {
    pages
        .iter()
        .map(|page| page.paper_w.max(page.paper_h).round())
        .collect()
}

fn layouts(app: &OpenCADStudio) -> Vec<String> {
    app.print_all
        .print_all_layouts
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

#[test]
fn the_dialog_lists_the_named_page_setups_and_each_layouts_sheet() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);

    assert_eq!(app.print_all.print_all_setup_names, vec![SETUP.to_string()]);
    for layout in layouts(&app) {
        assert_eq!(app.print_all.setup_choice(&layout), SetupChoice::Own);
        assert!(app.print_all.sheet_label(&layout).is_some(), "{layout}");
    }
    let a3 = app.print_all.print_all_setup_sheets[SETUP].clone();
    assert!(a3.starts_with("ISO A3"), "{a3}");
}

#[test]
fn each_layout_plots_with_the_named_page_setup_chosen_for_it() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    let own = long_sides(&app.print_all_pages().expect("own page setups plot"));

    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    let pages = app.print_all_pages().expect("the chosen setup plots");

    let order = layouts(&app);
    let first = order.iter().position(|name| name == "Layout1").unwrap();
    let second = order.iter().position(|name| name == "Layout2").unwrap();
    let sides = long_sides(&pages);
    assert_eq!(sides[first], own[first], "Layout1 keeps its own page setup");
    assert_eq!(sides[second], 420.0, "Layout2 plots on A3");
    // Choosing the layout's own setup again undoes the choice.
    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Own),
    );
    assert_eq!(long_sides(&app.print_all_pages().unwrap()), own);
}

#[test]
fn the_page_setup_for_the_selected_layouts_reaches_only_the_ticked_ones() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    edit(&mut app, PrintMsg::AllToggle("Layout1".into()));

    edit(
        &mut app,
        PrintMsg::AllSetupSelected(SetupChoice::Named(SETUP.into())),
    );

    assert_eq!(app.print_all.setup_choice("Layout1"), SetupChoice::Own);
    assert_eq!(
        app.print_all.setup_choice("Layout2"),
        SetupChoice::Named(SETUP.into())
    );
}

#[test]
fn select_by_paper_ticks_exactly_the_layouts_on_that_sheet() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    let a3 = app.print_all.sheet_label("Layout2").unwrap();
    assert!(app.print_all.sheet_labels().contains(&a3));

    edit(&mut app, PrintMsg::AllSelectPaper(a3));

    let ticked: Vec<&str> = app
        .print_all
        .print_all_layouts
        .iter()
        .filter(|(_, on)| *on)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(ticked, vec!["Layout2"]);
}

#[test]
fn a_named_page_setup_wins_over_the_shared_print_all_options() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    // The shared options stand in for the layouts' own page setups.
    app.print_all.print_all_settings_override = true;
    // As Options leaves them: a paper space plot of the layout.
    app.plot_ui.plot_dialog.paper_space = true;
    app.plot_ui.plot_dialog.area = "Layout".into();
    let shared = long_sides(&app.print_all_pages().unwrap());

    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    let sides = long_sides(&app.print_all_pages().unwrap());

    let second = layouts(&app)
        .iter()
        .position(|name| name == "Layout2")
        .unwrap();
    assert_eq!(sides[second], 420.0);
    let first = layouts(&app)
        .iter()
        .position(|name| name == "Layout1")
        .unwrap();
    assert_eq!(sides[first], shared[first]);
}

#[test]
fn saving_to_the_layouts_writes_the_chosen_setup_into_the_layout() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    let i = app.active_tab;
    let current = app.tabs[i].scene.session.current_layout.clone();
    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    edit(&mut app, PrintMsg::AllSaveToLayouts(true));

    let pages = app.print_all_pages().expect("the sheets plot");

    let stored = app.tabs[i]
        .scene
        .session
        .plot_settings_for("Layout2")
        .unwrap();
    assert!(
        stored.paper_size.starts_with("ISO_A3"),
        "{}",
        stored.paper_size
    );
    let second = layouts(&app)
        .iter()
        .position(|name| name == "Layout2")
        .unwrap();
    assert_eq!(long_sides(&pages)[second], 420.0);
    // The layout now holds the setup: it is its own again.
    assert_eq!(app.print_all.setup_choice("Layout2"), SetupChoice::Own);
    assert!(app
        .print_all
        .sheet_label("Layout2")
        .unwrap()
        .starts_with("ISO A3"));
    assert!(app.tabs[i].dirty);
    // The user stays on the layout they were on.
    assert_eq!(app.tabs[i].scene.session.current_layout, current);
}

#[test]
fn a_page_setup_deleted_after_it_was_chosen_is_reported() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    let i = app.active_tab;
    app.tabs[i].scene.page_setup_delete(SETUP);

    let Err(error) = app.print_all_pages() else {
        panic!("the setup is gone");
    };
    assert!(error.contains(SETUP), "{error}");

    // Reading the drawing again drops the stale choice.
    app.refresh_print_all_setups();
    assert_eq!(app.print_all.setup_choice("Layout2"), SetupChoice::Own);
    assert!(app.print_all_pages().is_ok());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn outputs_that_name_their_layouts_ignore_the_dialogs_choices() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    edit(
        &mut app,
        PrintMsg::AllSetup("Layout2".into(), SetupChoice::Named(SETUP.into())),
    );
    edit(&mut app, PrintMsg::AllSaveToLayouts(true));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("named.pdf");

    let (_, _, sheets) = app
        .export_pdf_layout_names(&path, &["Layout2".to_string()])
        .expect("the named layout publishes");

    let (_, width, height) = &sheets[0];
    assert_ne!(
        width.max(*height).round(),
        420.0,
        "its own page setup is used"
    );
    // The dialog's choices are back, and nothing was written to the layout.
    assert_eq!(
        app.print_all.setup_choice("Layout2"),
        SetupChoice::Named(SETUP.into())
    );
    assert!(app.print_all.print_all_save_to_layouts);
    let i = app.active_tab;
    let stored = app.tabs[i]
        .scene
        .session
        .plot_settings_for("Layout2")
        .unwrap();
    assert!(!stored.paper_size.starts_with("ISO_A3"));
}

#[test]
fn one_undo_takes_the_layouts_back_to_their_page_setups() {
    let mut app = app_with_a3_setup();
    open_print_all(&mut app);
    let i = app.active_tab;
    let before = app.tabs[i]
        .scene
        .session
        .plot_settings_for("Layout2")
        .unwrap();
    edit(
        &mut app,
        PrintMsg::AllSetupSelected(SetupChoice::Named(SETUP.into())),
    );
    edit(&mut app, PrintMsg::AllSaveToLayouts(true));
    app.print_all_pages().expect("the sheets plot");
    app.finish_pending_history(i);

    app.undo_active_tab();

    let after = app.tabs[i]
        .scene
        .session
        .plot_settings_for("Layout2")
        .unwrap();
    assert_eq!(after.paper_size, before.paper_size);
}

/// A layout with nothing on it would be a blank page: it is listed, and not
/// ticked beside a layout that holds something.
#[test]
fn an_empty_layout_is_listed_but_not_ticked() {
    let mut app = app_with_a3_setup();
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout2".to_string();
    app.tabs[i].scene.add_entity(document::EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(100.0, 0.0, 0.0),
    )));

    open_print_all(&mut app);

    let mut listed = app.print_all.print_all_layouts.clone();
    listed.sort();
    assert_eq!(listed, vec![("Layout1".to_string(), false), ("Layout2".to_string(), true)]);
}
