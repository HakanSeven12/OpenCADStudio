//! VIEWTEMPLATE: templates from a layer state, their scale, and what the linked
//! viewports keep.

use crate::app::OpenCADStudio;
use document::entities::{Line, Viewport};
use document::layer_state::{LayerState, LayerStateLayer, LayerStateMask};
use document::tables::{Layer, LineType};
use document::types::{Color, LineWeight, Transparency, Vector3};
use document::{Document, EntityType, Handle};
use ocs_session::view_templates::{self as templates, Property, Settings};

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

pub(super) fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

pub(super) fn output(app: &OpenCADStudio) -> String {
    app.command_line.history_plain_text()
}

pub(super) fn doc(app: &OpenCADStudio) -> &Document {
    &app.tabs[app.active_tab].scene.session.document
}

pub(super) fn doc_mut(app: &mut OpenCADStudio) -> &mut Document {
    let i = app.active_tab;
    &mut app.tabs[i].scene.session.document
}

pub(super) fn layer(app: &OpenCADStudio, name: &str) -> Handle {
    doc(app).layers.get(name).unwrap().handle
}

pub(super) fn viewport(app: &OpenCADStudio, handle: Handle) -> &Viewport {
    match doc(app).get_entity(handle) {
        Some(EntityType::Viewport(viewport)) => viewport,
        other => panic!("no viewport: {other:?}"),
    }
}

pub(super) fn scale(app: &OpenCADStudio, handle: Handle) -> f64 {
    app.tabs[app.active_tab]
        .scene
        .viewport_effective_scale(handle)
        .unwrap()
}

pub(super) fn select(app: &mut OpenCADStudio, viewports: &[Handle]) {
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.session.deselect_all();
    for handle in viewports {
        scene.select_entity(*handle, false);
    }
}

fn exceptions(app: &OpenCADStudio, handle: Handle) -> usize {
    app.tabs[app.active_tab]
        .scene
        .view_template_exceptions(handle)
        .count()
}

/// A drawing on a sheet with two viewports at 1:10, the layers E-LITE, A-FURN
/// and A-WALL, and the layer state "Plan": E-LITE frozen, A-FURN green in
/// linetype FENCE. The layers themselves are back as they were.
fn drawing() -> (OpenCADStudio, [Handle; 2]) {
    let mut app = new_app();
    let mut fence = LineType::new("FENCE");
    fence.handle = doc_mut(&mut app).allocate_handle();
    doc_mut(&mut app).line_types.add(fence).unwrap();
    for name in ["E-LITE", "A-FURN", "A-WALL"] {
        let mut layer = Layer::new(name);
        layer.handle = doc_mut(&mut app).allocate_handle();
        doc_mut(&mut app).layers.add(layer).unwrap();
    }
    let before = doc(&app).layers.get("A-FURN").unwrap().clone();
    doc_mut(&mut app)
        .layers
        .get_mut("E-LITE")
        .unwrap()
        .flags
        .frozen = true;
    let furniture = doc_mut(&mut app).layers.get_mut("A-FURN").unwrap();
    furniture.color = Color::from_index(3);
    furniture.line_type = "FENCE".into();
    doc_mut(&mut app).capture_layer_state("Plan", "");
    doc_mut(&mut app)
        .layers
        .get_mut("E-LITE")
        .unwrap()
        .flags
        .frozen = false;
    *doc_mut(&mut app).layers.get_mut("A-FURN").unwrap() = before;

    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let line = Line::from_points(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
    scene.add_entity(EntityType::Line(line));
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let viewports = [100.0, 300.0].map(|x| {
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(x, 100.0, 0.0);
        (viewport.width, viewport.height) = (150.0, 150.0);
        (viewport.view_height, viewport.custom_scale) = (1500.0, 0.1);
        viewport.view_direction = Vector3::UNIT_Z;
        viewport.turn_on();
        scene.add_entity(EntityType::Viewport(Box::new(viewport)))
    });
    app.finish_pending_history(i);
    app.tabs[i].dirty = false;
    (app, viewports)
}

/// [`drawing`] with the template "Plan" and both viewports linked to it.
pub(super) fn linked() -> (OpenCADStudio, [Handle; 2]) {
    let (mut app, viewports) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    select(&mut app, &viewports);
    run(&mut app, "VIEWTEMPLATE LINK plan");
    app.finish_pending_history(app.active_tab);
    // The window opens only for the command alone.
    assert!(app.active_modal.is_none());
    (app, viewports)
}

pub(super) fn undo_steps(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].history.undo_stack.len()
}

#[test]
fn a_layer_state_becomes_a_template_that_viewports_follow() {
    let (mut app, viewports) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan \"Floor plan\"");
    let all = templates::templates(doc(&app));
    assert_eq!(all.len(), 1, "{}", output(&app));
    assert_eq!(
        (all[0].name.as_str(), all[0].rules.len()),
        ("Floor plan", 2)
    );

    select(&mut app, &viewports);
    run(&mut app, "VIEWTEMPLATE LINK \"floor PLAN\"");
    app.finish_pending_history(app.active_tab);
    let steps = undo_steps(&app);
    let (lite, furniture) = (layer(&app, "E-LITE"), layer(&app, "A-FURN"));
    let fence = doc(&app).line_types.get("FENCE").unwrap().handle;
    for handle in viewports {
        assert_eq!(
            viewport(&app, handle).frozen_layers,
            [lite],
            "{}",
            output(&app)
        );
        let link = templates::link_of(doc(&app), handle).unwrap();
        let set = link
            .layers
            .iter()
            .find(|(layer, _)| *layer == furniture)
            .unwrap()
            .1;
        assert_eq!((set.frozen, set.linetype), (None, Some(fence)));
        assert!(set.color.is_some() && set.lineweight.is_none() && set.transparency.is_none());
        assert_eq!(exceptions(&app, handle), 0);
    }
    run(&mut app, "VIEWTEMPLATE LIST");
    let listed = "\"Floor plan\": 2 rule(s), scale: Not set, 2 viewport(s), 0 exception(s)";
    assert!(output(&app).contains(listed), "{}", output(&app));

    run(&mut app, "VIEWTEMPLATE UPDATE");
    app.finish_pending_history(app.active_tab);
    assert_eq!(undo_steps(&app), steps, "nothing to update is no undo step");
    run(&mut app, "U");
    for handle in viewports {
        assert!(
            viewport(&app, handle).frozen_layers.is_empty(),
            "one step for both"
        );
        assert!(templates::link_of(doc(&app), handle).is_none());
    }
}

/// Only what the state saves and what differs from the layer becomes a rule. A
/// name with a wildcard would hide other layers too.
#[test]
fn a_layer_state_gives_a_rule_for_each_layer_that_differs() {
    let (mut app, _) = drawing();
    let mut state = doc(&app).layer_state("Plan").unwrap();
    let mut wall = state
        .layers
        .iter()
        .find(|saved| saved.layer_name == "A-WALL")
        .unwrap()
        .clone();
    let mut hidden = Layer::new("*HIDDEN");
    hidden.handle = doc_mut(&mut app).allocate_handle();
    let mut system = wall.clone();
    (system.layer_name, system.layer_handle, system.frozen) =
        ("*HIDDEN".into(), hidden.handle, true);
    doc_mut(&mut app).layers.add(hidden).unwrap();
    state.layers.push(system);
    let rules = |app: &OpenCADStudio, state: &LayerState| {
        let rules = app.tabs[app.active_tab].scene.view_template_rules(state);
        rules
            .into_iter()
            .map(|rule| (rule.pattern, rule.settings))
            .collect::<Vec<_>>()
    };
    let only = |settings| vec![("A-WALL".to_string(), settings)];
    let of_wall = |app: &OpenCADStudio, state: &LayerState| {
        rules(app, state)
            .into_iter()
            .filter(|(name, _)| name == "A-WALL")
            .collect::<Vec<_>>()
    };
    // A layer that has another name now is found by its handle.
    for saved in &mut state.layers {
        if saved.layer_name == "A-FURN" {
            saved.layer_name = "OLD NAME".into();
        }
    }
    let names: Vec<String> = rules(&app, &state)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"E-LITE".to_string()) && names.contains(&"A-FURN".to_string()));

    let put = |state: &mut LayerState, saved: &LayerStateLayer| {
        *state
            .layers
            .iter_mut()
            .find(|one| one.layer_name == "A-WALL")
            .unwrap() = saved.clone();
    };
    wall.line_weight = LineWeight::Value(50);
    wall.transparency = Some(Transparency::from_percent_points(20.0));
    put(&mut state, &wall);
    let alpha = 0x0200_0000 | (255 - 51);
    let shown = Settings {
        lineweight: Some(50),
        transparency: Some(alpha),
        ..Default::default()
    };
    assert_eq!(of_wall(&app, &state), only(shown));
    wall.off = true;
    put(&mut state, &wall);
    let off = Settings {
        frozen: Some(true),
        ..Default::default()
    };
    assert_eq!(
        of_wall(&app, &state),
        only(off),
        "a hidden layer needs no colours"
    );
    state.mask = LayerStateMask::LINE_WEIGHT;
    let weight = Settings {
        lineweight: Some(50),
        ..Default::default()
    };
    assert_eq!(of_wall(&app, &state), only(weight));
    assert_eq!(rules(&app, &state).len(), 1);
}

#[test]
fn the_scale_reaches_locked_viewports_and_one_undo_takes_it_back() {
    let (mut app, [first, second]) = linked();
    if let Some(EntityType::Viewport(viewport)) = doc_mut(&mut app).get_entity_mut(first) {
        viewport.status.locked = true;
    }
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    app.finish_pending_history(app.active_tab);
    let wanted = scale(&app, second);
    assert_ne!(wanted, 0.1, "{}", output(&app));
    let scene = &app.tabs[app.active_tab].scene;
    for handle in [first, second] {
        assert_eq!(scale(&app, handle), wanted);
        assert_eq!(
            scene.viewport_display_scale_name(handle).as_deref(),
            Some("1:50")
        );
        assert_eq!(
            templates::link_of(doc(&app), handle).unwrap().scale,
            Some(wanted)
        );
        assert_eq!(exceptions(&app, handle), 0);
    }
    assert!(viewport(&app, first).status.locked);
    run(&mut app, "U");
    assert_eq!(
        [first, second].map(|handle| scale(&app, handle)),
        [0.1, 0.1]
    );
    assert_eq!(templates::templates(doc(&app))[0].scale, None);
}

#[test]
fn a_viewport_keeps_its_own_scale_until_reset() {
    let (mut app, [first, second]) = linked();
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    let fifty = scale(&app, second);
    select(&mut app, &[first]);
    run(&mut app, "VPSCALE 1:20");
    let own = scale(&app, first);
    assert_ne!(own, fifty);
    assert_eq!((exceptions(&app, first), exceptions(&app, second)), (1, 0));

    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:100");
    let hundred = scale(&app, second);
    assert!((hundred - fifty / 2.0).abs() < 1e-9);
    assert_eq!(scale(&app, first), own, "its own scale stays");
    let said = "VIEWTEMPLATE: 2 viewport(s) updated.";
    assert!(
        output(&app).ends_with(said),
        "both links know the new scale: {}",
        output(&app)
    );
    assert_eq!(exceptions(&app, first), 1);

    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE RESET");
    assert_eq!(
        (scale(&app, first), exceptions(&app, first)),
        (hundred, 0),
        "the newest scale"
    );
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(
        scene.viewport_display_scale_name(first).as_deref(),
        Some("1:100")
    );

    run(&mut app, "VIEWTEMPLATE SCALE Plan none");
    assert_eq!(scale(&app, first), hundred, "the scale is free, and stays");
    select(&mut app, &[first]);
    run(&mut app, "VPSCALE 1:20");
    assert_eq!(exceptions(&app, first), 0, "no scale, no exception");
}

/// The viewport that is open wins over the selection. In Model no viewport is
/// meant, whatever is selected.
#[test]
fn a_step_is_for_the_active_viewport_or_the_selected_ones() {
    let (mut app, [first, second]) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    let i = app.active_tab;
    let linked = |app: &OpenCADStudio, handle| templates::link_of(doc(app), handle).is_some();
    select(&mut app, &[second]);
    app.tabs[i].scene.session.active_viewport = Some(first);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    assert!(linked(&app, first) && !linked(&app, second));
    app.tabs[i].scene.session.active_viewport = None;

    let line = doc(&app)
        .entities()
        .find(|entity| matches!(entity, EntityType::Line(_)))
        .map(|line| line.common().handle)
        .unwrap();
    select(&mut app, &[second, line]);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    assert!(linked(&app, second) && !linked(&app, line));

    app.tabs[i].scene.set_current_layout("Model".into());
    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    assert!(linked(&app, first), "{}", output(&app));
}

/// A viewport that has the scale of the template already still takes its
/// annotation scale, and nothing of it is replaced.
#[test]
fn a_new_link_sets_the_annotation_scale() {
    let (mut app, [first, second]) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    select(&mut app, &[second]);
    run(&mut app, "VPSCALE 1:50");
    let fifty = scale(&app, second);
    select(&mut app, &[first]);
    run(&mut app, "VPSCALE 1:20");
    if let Some(EntityType::Viewport(viewport)) = doc_mut(&mut app).get_entity_mut(first) {
        viewport.custom_scale = fifty;
        viewport.view_height = viewport.height / fifty;
    }
    let annotation = |app: &OpenCADStudio, handle| {
        let scene = &app.tabs[app.active_tab].scene;
        scene.viewport_scale_handle(handle)
    };
    assert_ne!(annotation(&app, first), annotation(&app, second));
    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    let said = "1 viewport(s) follow \"Plan\", 0 setting(s) replaced.";
    assert!(output(&app).contains(said), "{}", output(&app));
    assert_eq!(annotation(&app, first), annotation(&app, second));

    run(&mut app, "VPSCALE 1:20");
    assert_ne!(annotation(&app, first), annotation(&app, second));
    run(&mut app, "VIEWTEMPLATE RESET");
    assert_eq!(
        annotation(&app, first),
        annotation(&app, second),
        "RESET too"
    );
}

/// A change is drawn at once. A step that changes nothing draws nothing.
#[test]
fn a_change_is_redrawn_and_marks_the_drawing() {
    let (mut app, [first, _]) = linked();
    let i = app.active_tab;
    let epoch = |app: &OpenCADStudio| app.tabs[i].scene.epochs.geometry_epoch;
    app.tabs[i].dirty = false;
    let before = epoch(&app);
    run(&mut app, "VIEWTEMPLATE UPDATE");
    assert!(
        epoch(&app) == before && !app.tabs[i].dirty,
        "nothing to draw"
    );
    app.handle_vp_layer_update(first, vec!["A-WALL".into()], Vec::new());
    app.tabs[i].dirty = false;
    let before = epoch(&app);
    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE RESET");
    assert!(
        epoch(&app) != before && app.tabs[i].dirty,
        "{}",
        output(&app)
    );
    app.tabs[i].dirty = false;
    run(&mut app, "VIEWTEMPLATE UNLINK");
    assert!(app.tabs[i].dirty);
    app.tabs[i].dirty = false;
    run(&mut app, "VIEWTEMPLATE UNLINK");
    assert!(!app.tabs[i].dirty, "no link is left");
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    assert!(app.tabs[i].dirty);
}

/// The objects on a layer whose color changes are drawn again.
#[test]
fn a_changed_layer_redraws_its_objects() {
    let (mut app, [first, _]) = drawing();
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(0.0, 100.0, 0.0));
    line.common.layer = "A-FURN".into();
    let i = app.active_tab;
    app.tabs[i].scene.set_current_layout("Model".into());
    let line = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i].scene.set_current_layout("Sheet".into());
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    select(&mut app, &[first]);
    let before = app.tabs[i].scene.epochs.geometry_epoch;
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    let redrawn = app.tabs[i].scene.replay_since(before).unwrap();
    assert!(
        redrawn.iter().any(|(handle, _)| *handle == line),
        "{redrawn:?}"
    );
}

#[test]
fn a_new_link_replaces_the_scale_and_says_so() {
    let (mut app, [first, _]) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    let said = "1 viewport(s) follow \"Plan\", 1 setting(s) replaced.";
    assert!(output(&app).contains(said), "{}", output(&app));
    assert_ne!(scale(&app, first), 0.1);
}

/// The count of replaced settings is that of all viewports, layers and scale.
#[test]
fn a_new_link_counts_what_it_replaces_in_every_viewport() {
    use document::objects::{KnownXRecordKind, XRecordValue};
    let (mut app, viewports) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    let furniture = layer(&app, "A-FURN");
    for handle in viewports {
        let color = KnownXRecordKind::LayerViewportColorOverride;
        let blue = XRecordValue::Int32(5);
        assert!(doc_mut(&mut app).set_layer_viewport_override(furniture, color, handle, blue));
    }
    select(&mut app, &viewports);
    run(&mut app, "VIEWTEMPLATE LINK Plan");
    let said = "2 viewport(s) follow \"Plan\", 4 setting(s) replaced.";
    assert!(output(&app).contains(said), "{}", output(&app));
}

/// Two very small scales are still two scales.
#[test]
fn a_very_small_scale_is_followed() {
    let (mut app, [first, _]) = linked();
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:5000000");
    let before = scale(&app, first);
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:10000000");
    assert!(
        (scale(&app, first) / before - 0.5).abs() < 1e-6,
        "{}",
        output(&app)
    );
}

#[test]
fn other_commands_make_exceptions_that_an_update_keeps() {
    let (mut app, [first, second]) = linked();
    run(&mut app, "VIEWTEMPLATE SCALE Plan 1:50");
    let i = app.active_tab;
    let wall = layer(&app, "A-WALL");

    app.tabs[i].scene.session.active_viewport = Some(first);
    app.handle_vp_layer_update(first, vec!["A-WALL".into()], Vec::new());
    app.tabs[i].scene.session.active_viewport = None;
    let found = app.tabs[i].scene.view_template_exceptions(first);
    assert_eq!(
        found.layers,
        [(wall, Property::Frozen)],
        "VPLAYER: {}",
        output(&app)
    );

    select(&mut app, &[second]);
    run(&mut app, "VPSCALE 1:20");
    let own = scale(&app, second);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(second, true);
    app.tabs[i].scene.select_entity(first, false);
    run(&mut app, "SYNCPVIEWPORTS");
    assert_eq!(scale(&app, first), own, "{}", output(&app));
    assert!(
        app.tabs[i].scene.view_template_exceptions(first).scale,
        "SYNCPVIEWPORTS"
    );

    doc_mut(&mut app).capture_layer_state("All on", "");
    select(&mut app, &[second]);
    app.restore_layer_state_here(i, "All on");
    let lite = layer(&app, "E-LITE");
    let restored = app.tabs[i].scene.view_template_exceptions(second).layers;
    assert!(restored.contains(&(lite, Property::Frozen)), "{restored:?}");

    let before = [first, second].map(|handle| app.tabs[i].scene.view_template_exceptions(handle));
    run(&mut app, "VIEWTEMPLATE UPDATE Plan");
    let after = [first, second].map(|handle| app.tabs[i].scene.view_template_exceptions(handle));
    assert_eq!(after, before);

    select(&mut app, &[first, second]);
    run(&mut app, "VIEWTEMPLATE RESET");
    assert_eq!(
        [first, second].map(|handle| exceptions(&app, handle)),
        [0, 0]
    );
    assert_eq!(viewport(&app, first).frozen_layers, [lite]);
}

/// UPDATE reaches the layers that came after the link, for the named template
/// or for all.
#[test]
fn update_applies_the_rules_to_new_layers() {
    for line in ["VIEWTEMPLATE UPDATE Plan", "VIEWTEMPLATE UPDATE"] {
        let (mut app, viewports) = linked();
        let mut all = templates::templates(doc(&app));
        for rule in &mut all[0].rules {
            if rule.pattern == "E-LITE" {
                rule.pattern = "E-*".into();
            }
        }
        templates::store(doc_mut(&mut app), &all);
        let mut power = Layer::new("E-POWR");
        power.handle = doc_mut(&mut app).allocate_handle();
        let power_layer = power.handle;
        doc_mut(&mut app).layers.add(power).unwrap();
        run(&mut app, line);
        for handle in viewports {
            assert!(
                viewport(&app, handle).frozen_layers.contains(&power_layer),
                "{line}"
            );
        }
    }
}

#[test]
fn unlink_and_delete_keep_the_look() {
    let (mut app, [first, second]) = linked();
    let lite = layer(&app, "E-LITE");
    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    let linked = |app: &OpenCADStudio, handle| templates::link_of(doc(app), handle).is_some();
    assert!(!linked(&app, first) && linked(&app, second));
    run(&mut app, "VIEWTEMPLATE DELETE Plan");
    assert!(!linked(&app, second) && templates::templates(doc(&app)).is_empty());
    for handle in [first, second] {
        assert_eq!(viewport(&app, handle).frozen_layers, [lite]);
    }
    run(&mut app, "U");
    assert!(linked(&app, second), "{}", output(&app));
}

#[test]
fn a_refused_step_changes_nothing() {
    let (mut app, [first, _]) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    app.finish_pending_history(app.active_tab);
    app.tabs[app.active_tab].dirty = false;
    let (steps, objects) = (undo_steps(&app), doc(&app).objects.len());
    let sheet = app.tabs[app.active_tab]
        .scene
        .current_layout_sheet_viewport_handle();
    let line = doc(&app)
        .entities()
        .find(|entity| matches!(entity, EntityType::Line(_)))
        .map(|line| line.common().handle)
        .unwrap();
    let refused: [(&[Handle], &str, &str); 9] = [
        (&[first], "FROMSTATE Missing", "no layer state \"Missing\""),
        (&[first], "FROMSTATE Plan PLAN", "\"PLAN\" already exists"),
        (&[first], "LINK Missing", "no view template \"Missing\""),
        (&[], "LINK Plan", "select one or more layout viewports"),
        (&[sheet], "LINK Plan", "select one or more layout viewports"),
        (&[line], "LINK Plan", "select one or more layout viewports"),
        (&[first], "SCALE Plan big", "\"big\" is not a scale"),
        (&[first], "DELETE Missing", "no view template \"Missing\""),
        (&[first], "FROB", "use LIST, FROMSTATE"),
    ];
    for (selected, step, reason) in refused {
        select(&mut app, selected);
        let said = output(&app).matches(reason).count();
        run(&mut app, &format!("VIEWTEMPLATE {step}"));
        app.finish_pending_history(app.active_tab);
        assert_eq!(
            output(&app).matches(reason).count(),
            said + 1,
            "{step}: {}",
            output(&app)
        );
        assert_eq!(undo_steps(&app), steps, "{step}");
        assert_eq!(doc(&app).objects.len(), objects, "{step}");
        assert!(!app.tabs[app.active_tab].dirty, "{step}");
    }
}

/// A link names the template and the layers of its own drawing: a paste there
/// keeps it, and every way into another drawing drops it.
#[test]
fn a_link_does_not_leave_its_drawing() {
    let (mut app, [first, _]) = linked();
    let source = app.active_tab;
    let link = templates::link_of(doc(&app), first).unwrap();
    app.copy_entities_to_clipboard(source, &[first], glam::DVec3::ZERO);
    let own = app.finalize_paste(source, None);
    assert_eq!(templates::link_of(doc(&app), own[0]), Some(link));

    let from = doc(&app).clone();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs.len() - 1;
    app.active_tab = target;
    let pasted = app.finalize_paste(target, None);
    assert!(matches!(
        doc(&app).get_entity(pasted[0]),
        Some(EntityType::Viewport(_))
    ));
    assert!(templates::link_of(doc(&app), pasted[0]).is_none(), "paste");

    let any_link = |document: &Document| {
        let mut viewports = document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Viewport(_)));
        viewports.any(|entity| templates::link_of(document, entity.common().handle).is_some())
    };
    let _ = app.insert_layouts_from(&from, vec!["Sheet".into()]);
    assert!(app.tabs[target]
        .scene
        .layout_names()
        .contains(&"Sheet".to_string()));
    assert!(!any_link(doc(&app)), "layout from a template file");

    let mut out = Document::new();
    crate::modules::insert::wblock::extract_entities_into(&from, &[first], &mut out).unwrap();
    assert!(out
        .entities()
        .any(|entity| matches!(entity, EntityType::Viewport(_))));
    assert!(any_link(&from) && !any_link(&out), "WBLOCK");

    let id = app.tabs[target].id;
    app.active_tab = source;
    let request = format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"vt","document_id":{id},"handles":["{:X}"]}}"#,
        first.value()
    );
    let before = app.tabs[target].scene.session.document.entities().count();
    let _ = app.automation_op(&request);
    let document = &app.tabs[target].scene.session.document;
    assert!(document.entities().count() > before);
    assert!(!any_link(document), "copy to another open drawing");
}

/// The linetype of a rule is in use before any layer matches it.
#[test]
fn purge_keeps_the_linetypes_of_templates() {
    let (mut app, _) = drawing();
    doc_mut(&mut app).delete_layer_state("Plan");
    run(&mut app, "PURGE LINETYPES");
    assert!(!doc(&app).line_types.contains("FENCE"), "{}", output(&app));

    let (mut app, _) = drawing();
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan");
    doc_mut(&mut app).delete_layer_state("Plan");
    run(&mut app, "PURGE LINETYPES");
    assert!(doc(&app).line_types.contains("FENCE"), "{}", output(&app));
}
