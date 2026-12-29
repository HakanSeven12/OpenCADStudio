//! New layers and view templates: a step that adds or renames a layer applies
//! the rules to it, and an opened drawing says which layers wait.

use super::view_templates_tests::{doc, doc_mut, layer, linked, output, run, undo_steps, viewport};
use crate::app::OpenCADStudio;
use crate::ui::messages::FileOpenMsg;
use document::entities::{Insert, Line};
use document::objects::{KnownXRecordKind, ObjectType};
use document::tables::{BlockRecord, Layer};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use ocs_session::view_templates::{self as templates, Link};
use std::path::{Path, PathBuf};

/// [`linked`] with the rules on `E-*` (frozen) and `A-FURN*` (green, linetype
/// FENCE).
fn by_pattern() -> (OpenCADStudio, [Handle; 2]) {
    let (mut app, viewports) = linked();
    let mut all = templates::templates(doc(&app));
    for rule in &mut all[0].rules {
        rule.pattern = match rule.pattern.as_str() {
            "E-LITE" => "E-*".into(),
            other => format!("{other}*"),
        };
    }
    templates::store(doc_mut(&mut app), &all);
    run(&mut app, "VIEWTEMPLATE UPDATE");
    app.finish_all_pending_history();
    (app, viewports)
}

fn add_silently(document: &mut Document, name: &str) -> Handle {
    let mut layer = Layer::new(name);
    layer.handle = document.allocate_handle();
    let handle = layer.handle;
    document.layers.add(layer).unwrap();
    handle
}

/// What a template can change in a drawing: the layers, the links, the frozen
/// layers and every object.
type State = (
    Vec<Layer>,
    Vec<(Option<Link>, Vec<Handle>)>,
    Vec<(Handle, ObjectType)>,
);

fn state(app: &OpenCADStudio, viewports: &[Handle]) -> State {
    let document = doc(app);
    let mut objects: Vec<_> = document
        .objects
        .iter()
        .map(|(handle, object)| (*handle, object.clone()))
        .collect();
    objects.sort_by_key(|(handle, _)| *handle);
    (
        document.layers.iter().cloned().collect(),
        viewports
            .iter()
            .map(|one| {
                let frozen = viewport(app, *one).frozen_layers.clone();
                (templates::link_of(document, *one), frozen)
            })
            .collect(),
        objects,
    )
}

fn frozen(app: &OpenCADStudio, viewports: &[Handle], name: &str) -> Vec<bool> {
    let layer = layer(app, name);
    let shows = |one: &Handle| viewport(app, *one).frozen_layers.contains(&layer);
    viewports.iter().map(shows).collect()
}

fn overridden(app: &OpenCADStudio, viewports: &[Handle], name: &str) -> Vec<bool> {
    let kind = KnownXRecordKind::LayerViewportColorOverride;
    let found = doc(app).layer_viewport_overrides(layer(app, name), kind);
    viewports
        .iter()
        .map(|one| found.iter().any(|(viewport, _)| viewport == one))
        .collect()
}

/// Whichever way the layer comes, one undo takes it and its viewport settings
/// away, and one redo brings both back.
#[test]
fn a_new_layer_follows_the_rules_in_the_step_that_adds_it() {
    type Add = fn(&mut OpenCADStudio, &str);
    let ways: [(&str, Add); 3] = [
        ("the command line", |app, name| {
            run(app, &format!("-LAYER New {name}"));
        }),
        ("a step that keeps the whole structure", |app, name| {
            let i = app.active_tab;
            app.push_undo_snapshot(i, "IMPORT");
            add_silently(doc_mut(app), name);
            app.tabs[i].dirty = true;
        }),
        ("a step that keeps the layer table only", |app, name| {
            let i = app.active_tab;
            let undo = app.begin_layer_undo(i, "LAYER NEW", &[name.to_string()]);
            add_silently(doc_mut(app), name);
            app.tabs[i].dirty = true;
            app.commit_layer_undo(i, undo);
        }),
    ];
    for (way, add) in ways {
        for name in ["E-POWR", "A-FURN-NEW"] {
            let (mut app, viewports) = by_pattern();
            let (before, steps) = (state(&app, &viewports), undo_steps(&app));
            add(&mut app, name);
            app.finish_all_pending_history();
            let hides = name == "E-POWR";
            assert_eq!(frozen(&app, &viewports, name), [hides; 2], "{way}: {name}");
            assert_eq!(overridden(&app, &viewports, name), [!hides; 2], "{way}");
            assert_eq!(undo_steps(&app), steps + 1, "{way}: one step");
            assert_eq!(templates::waiting_layers(doc(&app)), 0, "{way}");
            let after = state(&app, &viewports);

            app.undo_active_tab();
            assert_eq!(state(&app, &viewports), before, "{way}: undo {name}");
            app.redo_active_tab();
            assert_eq!(state(&app, &viewports), after, "{way}: redo {name}");
            app.undo_active_tab();
            assert_eq!(state(&app, &viewports), before, "{way}: undo again");
        }
    }
}

/// The Layer Manager adds `Layer1` first and gives it the typed name in a step
/// of its own.
#[test]
fn a_layer_named_in_the_layer_manager_follows_the_rules() {
    let (mut app, viewports) = by_pattern();
    let i = app.active_tab;
    let _ = app.on_layer_new();
    app.finish_all_pending_history();
    assert_eq!(app.tabs[i].layers.editing.as_deref(), Some("Layer1"));
    assert_eq!(frozen(&app, &viewports, "Layer1"), [false; 2]);
    let (before, steps) = (state(&app, &viewports), undo_steps(&app));

    app.tabs[i].layers.edit_buf = "E-POWR".into();
    let _ = app.commit_layer_rename(false);
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "E-POWR"), [true; 2]);
    assert_eq!(undo_steps(&app), steps + 1);
    let row = app.tabs[i].layers.layers.iter();
    let row = row.clone().find(|row| row.name == "E-POWR").unwrap();
    let columns = app.tabs[i].layers.vp_cols.iter().zip(&row.vp_frozen);
    let shown: Vec<bool> = columns
        .filter(|(column, _)| viewports.contains(&column.handle))
        .map(|(_, frozen)| *frozen)
        .collect();
    assert_eq!(shown, [true; 2], "the panel shows the freeze");
    app.undo_active_tab();
    assert_eq!(state(&app, &viewports), before);
}

/// A step speaks for the layers it adds. A rule that was not applied yet, a
/// layer that waits and an exception are for `UPDATE`.
#[test]
fn a_step_leaves_the_other_layers_alone() {
    let (mut app, [first, second]) = by_pattern();
    let waits = add_silently(doc_mut(&mut app), "E-WAITS");
    let mut all = templates::templates(doc(&app));
    all[0].rules[0].pattern = "A-WALL".into();
    all[0].rules[1].pattern = "E-*".into();
    templates::store(doc_mut(&mut app), &all);
    let frozen_before = viewport(&app, second).frozen_layers.clone();
    let known = templates::link_of(doc(&app), second).unwrap().layers;
    app.finish_all_pending_history();
    run(&mut app, "-LAYER New E-NEW");
    app.finish_all_pending_history();
    let new = layer(&app, "E-NEW");
    let link = templates::link_of(doc(&app), second).unwrap();
    assert!(!link.layers.iter().any(|(layer, _)| *layer == waits));
    let others = link.layers.into_iter().filter(|(layer, _)| *layer != new);
    assert_eq!(others.collect::<Vec<_>>(), known);
    for one in [first, second] {
        let now = viewport(&app, one).frozen_layers.iter();
        let now: Vec<Handle> = now.copied().filter(|layer| *layer != new).collect();
        assert_eq!(now, frozen_before);
    }
}

/// Without a template, a link or a rule for the layer, nothing is said and no
/// viewport changes.
#[test]
fn a_layer_no_rule_speaks_of_changes_no_viewport() {
    let (mut app, viewports) = by_pattern();
    let said = output(&app).matches("updated").count();
    run(&mut app, "-LAYER New S-BEAM");
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "S-BEAM"), [false; 2]);
    assert_eq!(output(&app).matches("updated").count(), said);
    // The template has seen it, so a freeze by hand is an exception from here.
    let link = templates::link_of(doc(&app), viewports[0]).unwrap();
    let beam = layer(&app, "S-BEAM");
    assert!(link.layers.iter().any(|(layer, _)| *layer == beam));

    super::view_templates_tests::select(&mut app, &viewports);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    run(&mut app, "-LAYER New E-POWR");
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "E-POWR"), [false; 2]);
    assert_eq!(output(&app).matches("updated").count(), said);
}

/// A layer made in the block editor waits for the save, whose step then holds
/// the viewports too.
#[test]
fn a_layer_made_in_the_block_editor_follows_at_the_save() {
    let (mut app, viewports) = by_pattern();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let line = EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X));
    scene.define_block_raw("DESK", Vector3::ZERO, vec![line]);
    scene.set_current_layout("Model".into());
    let desk = scene.add_entity(EntityType::Insert(Box::new(Insert::new("DESK", Vector3::ZERO))));
    app.finish_all_pending_history();
    let (before, steps) = (state(&app, &viewports), undo_steps(&app));

    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", desk.value()));
    assert!(app.tabs[i].active_block_edit.is_some());
    run(&mut app, "-LAYER New E-DESK");
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "E-DESK"), [false; 2]);
    let _ = app.dispatch_command("BSAVE");
    let _ = app.dispatch_command("BCLOSE");
    app.finish_all_pending_history();
    assert!(app.tabs[i].active_block_edit.is_none());
    assert_eq!(frozen(&app, &viewports, "E-DESK"), [true; 2]);
    assert_eq!(undo_steps(&app), steps + 1);
    let after = state(&app, &viewports);
    app.undo_active_tab();
    assert_eq!(state(&app, &viewports), before);
    app.redo_active_tab();
    assert_eq!(state(&app, &viewports), after);
}

fn write_plan(path: &Path, layers: &[&str]) {
    let mut plan = Document::new();
    for name in layers {
        add_silently(&mut plan, name);
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0));
        line.common.layer = (*name).into();
        plan.add_entity(EntityType::Line(line)).unwrap();
    }
    crate::io::save(&plan, path).unwrap();
}

/// [`by_pattern`] with an xref to `plan.dwg`, which has the layer E-LITE.
fn with_xref(dir: &Path) -> (OpenCADStudio, [Handle; 2]) {
    let (mut app, viewports) = by_pattern();
    write_plan(&dir.join("plan.dwg"), &["E-LITE"]);
    let document = doc_mut(&mut app);
    let mut block = BlockRecord::new("plan");
    block.flags.is_xref = true;
    block.xref_path = "plan.dwg".into();
    block.handle = document.allocate_handle();
    document.block_records.add(block).unwrap();
    let insert = Insert::new("plan", Vector3::ZERO);
    document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("host.dwg"));
    app.finish_all_pending_history();
    run(&mut app, "XREF Reload plan");
    app.finish_all_pending_history();
    (app, viewports)
}

/// The rules reach an xref's layers as it comes, and a bind, which gives them
/// names that `E-*` does not match, does not show them again.
#[test]
fn xref_layers_follow_and_keep_their_look_at_a_bind() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, viewports) = with_xref(dir.path());
    assert_eq!(frozen(&app, &viewports, "plan|E-LITE"), [true; 2]);
    run(&mut app, "XREF Bind plan");
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "plan$0$E-LITE"), [true; 2]);
}

fn open(app: &mut OpenCADStudio, path: PathBuf) {
    let task = app.update(crate::app::Message::FileOpen(FileOpenMsg::OpenRecent(path)));
    app.drive_headless_task(task).unwrap();
}

const NOTE: &str = "match the rules of view templates";

/// Opening changes nothing. It says how many layers wait, after the xrefs are
/// in, and so does a reference that is read again after a save elsewhere.
#[test]
fn an_opened_drawing_says_which_layers_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (host, plan) = (dir.path().join("host.dwg"), dir.path().join("plan.dwg"));
    let (app, viewports) = with_xref(dir.path());
    crate::io::save(doc(&app), &host).unwrap();

    let mut quiet = OpenCADStudio::new_for_test();
    open(&mut quiet, host.clone());
    assert!(
        doc(&quiet).layers.contains("plan|E-LITE"),
        "{}",
        output(&quiet)
    );
    assert!(!output(&quiet).contains(NOTE), "{}", output(&quiet));

    write_plan(&plan, &["E-LITE", "E-POWR", "S-BEAM"]);
    let mut app = OpenCADStudio::new_for_test();
    open(&mut app, host);
    let note = format!("VIEWTEMPLATE: 1 new layer(s) {NOTE}");
    assert_eq!(output(&app).matches(&note).count(), 1, "{}", output(&app));
    assert_eq!(frozen(&app, &viewports, "plan|E-POWR"), [false; 2]);
    assert!(!app.tabs[app.active_tab].dirty);
    assert_eq!(undo_steps(&app), 0);

    app.reload_xrefs_pointing_at(usize::MAX, &plan);
    assert_eq!(output(&app).matches(&note).count(), 2, "{}", output(&app));
    assert_eq!(frozen(&app, &viewports, "plan|E-POWR"), [false; 2]);

    run(&mut app, "VIEWTEMPLATE UPDATE");
    app.finish_all_pending_history();
    assert_eq!(frozen(&app, &viewports, "plan|E-POWR"), [true; 2]);
    assert_eq!(templates::waiting_layers(doc(&app)), 0);
}
