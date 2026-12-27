//! The view template of viewports in the Properties palette, and the marks of
//! their exceptions in the Layer Manager.

use super::view_templates_tests::{
    doc, doc_mut, layer, linked, output, run, scale, select, viewport,
};
use crate::app::{Message, OpenCADStudio};
use crate::scene::model::object::{PropValue, Property as Row};
use crate::ui::messages::HistoryMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::layers::LayerMsg;
use document::Handle;
use ocs_session::view_templates::{self as templates, Property};

const TEMPLATE: &str = "vp_view_template";
const EXCEPTIONS: &str = "vp_template_exceptions";

fn row(app: &OpenCADStudio, field: &str) -> Option<Row> {
    let sections = &app.tabs[app.active_tab].properties.sections;
    let mut rows = sections.iter().flat_map(|section| &section.props);
    rows.find(|row| row.field == field).cloned()
}

/// The template that the palette shows, and its list.
fn template(app: &OpenCADStudio) -> (String, Vec<String>) {
    match row(app, TEMPLATE).expect("a template row").value {
        PropValue::Choice { selected, options } => (selected, options),
        other => panic!("not a list: {other:?}"),
    }
}

/// The number of exceptions that the palette shows.
fn count(app: &OpenCADStudio) -> Option<String> {
    row(app, EXCEPTIONS).map(|row| match row.value {
        PropValue::ReadOnly(count) => count,
        other => panic!("not a number: {other:?}"),
    })
}

fn show(app: &mut OpenCADStudio, viewports: &[Handle]) {
    select(app, viewports);
    app.refresh_properties();
}

fn pick(app: &mut OpenCADStudio, name: &str) {
    let row = row(app, TEMPLATE).unwrap();
    let _ = app
        .set_property_value(row, &serde_json::json!(name))
        .unwrap();
    app.finish_pending_history(app.active_tab);
    app.refresh_properties();
}

fn back(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Prop(PropMsg::BackToViewTemplate));
    app.finish_pending_history(app.active_tab);
}

fn steps(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].history.undo_stack.len()
}

fn follows(app: &OpenCADStudio, viewport: Handle) -> bool {
    templates::link_of(doc(app), viewport).is_some()
}

fn column(app: &OpenCADStudio, viewport: Handle) -> usize {
    let columns = &app.tabs[app.active_tab].layers.vp_cols;
    columns
        .iter()
        .position(|one| one.handle == viewport)
        .unwrap()
}

/// The marks of `viewport` in the Layer Manager.
fn marks(app: &OpenCADStudio, viewport: Handle) -> Vec<(String, Property)> {
    let column = column(app, viewport);
    let mut marks = Vec::new();
    for layer in &app.tabs[app.active_tab].layers.layers {
        for property in &layer.vp_exceptions[column] {
            marks.push((layer.name.clone(), *property));
        }
    }
    marks.sort_by_key(|(name, property)| (name.clone(), format!("{property:?}")));
    marks
}

/// The marks are the exceptions of the drawing itself.
fn assert_marks_agree(app: &OpenCADStudio, viewports: [Handle; 2]) {
    let scene = &app.tabs[app.active_tab].scene;
    for viewport in viewports {
        let mut found: Vec<(String, Property)> = scene
            .view_template_exceptions(viewport)
            .layers
            .into_iter()
            .map(|(handle, property)| {
                let layer = doc(app).layers.iter().find(|layer| layer.handle == handle);
                (layer.unwrap().name.clone(), property)
            })
            .collect();
        found.sort_by_key(|(name, property)| (name.clone(), format!("{property:?}")));
        assert_eq!(marks(app, viewport), found);
    }
}

fn freeze(app: &mut OpenCADStudio, name: &str, viewport: Handle) {
    let column = column(app, viewport);
    let _ = app.update(Message::Layer(LayerMsg::ToggleVpFreeze(
        name.into(),
        column,
    )));
    app.finish_pending_history(app.active_tab);
}

#[test]
fn the_palette_links_and_unlinks_a_viewport() {
    let (mut app, [first, second]) = linked();
    show(&mut app, &[first]);
    assert_eq!(
        template(&app),
        ("Plan".into(), vec!["None".into(), "Plan".into()])
    );
    assert_eq!(count(&app).as_deref(), Some("0"));

    pick(&mut app, "None");
    assert!(!follows(&app, first) && follows(&app, second));
    assert_eq!(template(&app).0, "None");
    assert_eq!(count(&app), None, "nothing to differ from");
    // It stays as it looks.
    assert!(viewport(&app, first)
        .frozen_layers
        .contains(&layer(&app, "E-LITE")));

    pick(&mut app, "Plan");
    assert!(follows(&app, first));
    assert_eq!(template(&app).0, "Plan");
    assert!(output(&app).contains("follow \"Plan\""));

    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(!follows(&app, first));
    assert_eq!(template(&app).0, "None");
}

#[test]
fn the_same_template_again_is_no_step() {
    let (mut app, [first, second]) = linked();
    freeze(&mut app, "A-WALL", first);
    show(&mut app, &[first, second]);
    let before = steps(&app);
    let said = output(&app);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    pick(&mut app, "Plan");
    assert_eq!(steps(&app), before);
    assert_eq!(output(&app), said);
    assert!(!app.tabs[i].dirty, "the drawing is as it was");
    assert_eq!(count(&app).as_deref(), Some("1"), "the exception stays");
    pick(&mut app, "None");
    pick(&mut app, "None");
    assert_eq!(steps(&app), before + 1);
}

#[test]
fn several_viewports_share_the_rows() {
    let (mut app, [first, second]) = linked();
    freeze(&mut app, "A-WALL", first);
    freeze(&mut app, "A-WALL", second);
    freeze(&mut app, "A-FURN", second);
    show(&mut app, &[first, second]);
    assert_eq!(template(&app).0, "Plan");
    assert_eq!(count(&app).as_deref(), Some("3"));

    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    show(&mut app, &[first, second]);
    assert_eq!(template(&app).0, "*VARIES*");
    assert_eq!(count(&app).as_deref(), Some("2"), "of the one that follows");

    pick(&mut app, "Plan");
    assert!(follows(&app, first) && follows(&app, second));
    assert_eq!(template(&app).0, "Plan");
}

#[test]
fn back_to_template_ends_the_exceptions_in_one_step() {
    let (mut app, viewports) = linked();
    let [first, second] = viewports;
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:20");
    let twenty = scale(&app, second);
    show(&mut app, &viewports);
    back(&mut app);
    let before = steps(&app);
    let said = output(&app);
    back(&mut app);
    assert_eq!(steps(&app), before, "nothing to take back");
    assert_eq!(output(&app), said);

    freeze(&mut app, "A-WALL", first);
    freeze(&mut app, "E-LITE", second);
    let i = app.active_tab;
    app.tabs[i].scene.set_viewport_scale_factor_for(second, 0.5);
    app.refresh_properties();
    assert_eq!(count(&app).as_deref(), Some("3"), "the scale counts too");

    let before = steps(&app);
    back(&mut app);
    assert_eq!(steps(&app), before + 1);
    assert_eq!(count(&app).as_deref(), Some("0"));
    assert_eq!(scale(&app, second), twenty);
    assert!(marks(&app, first).is_empty() && marks(&app, second).is_empty());
    assert!(!viewport(&app, first)
        .frozen_layers
        .contains(&layer(&app, "A-WALL")));
}

#[test]
fn the_rows_are_only_for_viewports_that_can_follow() {
    let (mut app, [first, _]) = linked();
    let i = app.active_tab;
    let sheet = app.tabs[i].scene.current_layout_sheet_viewport_handle();
    show(&mut app, &[sheet]);
    assert!(row(&app, TEMPLATE).is_none());

    show(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE DELETE Plan");
    assert!(row(&app, "vp_layer_overrides").is_some());
    assert!(row(&app, TEMPLATE).is_none() && row(&app, EXCEPTIONS).is_none());
}

/// #6074: a viewport cell changes every selected layer in just its own
/// viewport. Each change can be undone in one step.
#[test]
fn layer_select_all_applies_viewport_cells_to_the_selected_rows() {
    use crate::ui::window::shortcuts::ShortcutMsg;
    let (mut app, [first, second]) = linked();
    let _ = app.dispatch_command("LAYERS");
    let _ = app.update(Message::Layer(LayerMsg::ManagerFilterChanged("A-".into())));
    let _ = app.update(Message::Layer(LayerMsg::Select("A-WALL".into())));
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("CTRL+A".into())));
    let at = column(&app, first);
    freeze(&mut app, "A-FURN", first);
    assert_eq!(marks(&app, first).len(), 2);
    let _ = app.update(Message::Layer(LayerMsg::VpTransparencySet(
        "A-WALL".into(),
        at,
        40,
    )));
    assert_eq!(marks(&app, first).len(), 4);
    app.set_layer_viewport_color(
        app.active_tab,
        "A-FURN",
        first,
        document::types::Color::from_index(5),
    );
    assert_eq!(marks(&app, first).len(), 6);
    assert!(marks(&app, second).is_empty());
    for left in [4, 2, 0] {
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(marks(&app, first).len(), left);
    }
}

/// Each way to change a layer in a viewport marks it, and an undo and a redo
/// keep the marks and the count of the palette right.
#[test]
fn the_marks_agree_with_the_exceptions_after_an_undo() {
    let (mut app, viewports) = linked();
    let [first, _] = viewports;
    show(&mut app, &[first]);
    assert!(marks(&app, first).is_empty());
    let i = app.active_tab;
    let at = column(&app, first);

    freeze(&mut app, "A-WALL", first);
    assert_eq!(marks(&app, first), [("A-WALL".into(), Property::Frozen)]);
    let blue = document::types::Color::from_index(5);
    assert_eq!(count(&app).as_deref(), Some("1"));
    app.set_layer_viewport_color(i, "A-FURN", first, blue);
    assert_eq!(count(&app).as_deref(), Some("2"));
    let messages = [
        LayerMsg::VpLinetypeSet("A-WALL".into(), at, "FENCE".into()),
        LayerMsg::VpLineweightSet("A-WALL".into(), at, document::types::LineWeight::Value(50)),
        LayerMsg::VpTransparencySet("A-WALL".into(), at, 40),
    ];
    for (n, message) in messages.into_iter().enumerate() {
        let _ = app.update(Message::Layer(message));
        assert_marks_agree(&app, viewports);
        assert_eq!(count(&app), Some((n + 3).to_string()));
    }
    let all = marks(&app, first);
    assert_eq!(all.len(), 5);
    assert!(all.contains(&("A-FURN".into(), Property::Color)));

    for left in (0..5).rev() {
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_marks_agree(&app, viewports);
        assert_eq!(marks(&app, first).len(), left);
        assert_eq!(count(&app), Some(left.to_string()));
    }
    for _ in 0..5 {
        let _ = app.update(Message::History(HistoryMsg::Redo));
        assert_marks_agree(&app, viewports);
    }
    assert_eq!(marks(&app, first), all);

    back(&mut app);
    assert!(marks(&app, first).is_empty());
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(marks(&app, first), all);
}

#[test]
fn commands_mark_exceptions_too() {
    let (mut app, viewports) = linked();
    let [first, _] = viewports;
    show(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    assert_eq!(template(&app).0, "None");
    assert!(marks(&app, first).is_empty());
    // The settings that no link explains are exceptions of the new one.
    freeze(&mut app, "A-WALL", first);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    assert_eq!(count(&app).as_deref(), Some("1"));
    assert_marks_agree(&app, viewports);
    assert_eq!(marks(&app, first), [("A-WALL".into(), Property::Frozen)]);
}

#[test]
fn the_count_follows_the_other_ways_to_change_a_layer() {
    let (mut app, viewports) = linked();
    let [first, _] = viewports;
    show(&mut app, &[first]);
    let i = app.active_tab;

    let color = crate::command::VpOverrideChannel::Color;
    app.handle_vp_layer_override(first, "A-WALL", color, "1");
    assert_eq!(count(&app).as_deref(), Some("1"), "VPLAYER");
    assert_marks_agree(&app, viewports);

    for message in [
        LayerMsg::Select("A-WALL".into()),
        LayerMsg::Delete,
        LayerMsg::DeleteConfirm,
    ] {
        let _ = app.update(Message::Layer(message));
    }
    assert!(doc(&app).layers.get("A-WALL").is_none(), "{}", output(&app));
    assert_eq!(count(&app).as_deref(), Some("0"), "a deleted layer");
    assert_marks_agree(&app, viewports);

    let _ = doc_mut(&mut app).capture_layer_state("All on", "");
    app.restore_layer_state_here(i, "All on");
    assert_ne!(count(&app).as_deref(), Some("0"), "a layer state");
    assert_marks_agree(&app, viewports);
}
