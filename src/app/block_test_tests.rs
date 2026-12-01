use super::{Message, ModalKind, OpenCADStudio};
use document::entities::{Insert, Line};
use document::types::Vector3;
use document::{EntityType, Handle};
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
use crate::ui::messages::DocTabMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::BlockEditMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::BlockStatePickMsg;

fn fixture() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "SAMPLE",
        Vector3::new(10.0, 20.0, 0.0),
        vec![EntityType::Line(Line::from_points(
            Vector3::new(10.0, 20.0, 0.0),
            Vector3::new(15.0, 20.0, 0.0),
        ))],
    );
    app.tabs[i]
        .scene
        .session.document
        .block_records
        .get_mut("SAMPLE")
        .unwrap()
        .base_point = Vector3::new(10.0, 20.0, 0.0);
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Insert::new(
            "SAMPLE",
            Vector3::new(100.0, 200.0, 0.0),
        )))
        .unwrap();
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    (app, i, reference)
}

#[test]
fn block_test_uses_unsaved_definition_and_preserves_editor_history_and_view() {
    let (mut app, source, _) = fixture();
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 12,20 2"}"#)["ok"],
        true
    );
    app.finish_pending_history(source);
    let document = app.tabs[source].scene.session.document.clone();
    let depth = app.tabs[source].history.undo_stack.len();
    let camera = app.tabs[source].scene.view_state.camera.borrow().clone();
    let source_id = app.tabs[source].id;
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"BTESTBLOCK"}"#)["ok"],
        true
    );
    let test = app.active_tab;
    assert_ne!(app.tabs[test].id, source_id);
    assert!(app.tabs[test].active_block_edit.is_none());
    assert_eq!(
        app.tabs[test].scene.session.document.block_records.get("SAMPLE"),
        document.block_records.get("SAMPLE")
    );
    let model = app.tabs[test]
        .scene
        .session.document
        .header
        .model_space_block_handle;
    let top: Vec<_> = app.tabs[test]
        .scene
        .session.document
        .entities()
        .filter(|e| {
            e.common().owner_handle == model
                && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
        })
        .collect();
    assert_eq!(top.len(), 1);
    let EntityType::Insert(reference) = top[0] else {
        panic!("missing test reference")
    };
    assert_eq!(reference.insert_point, Vector3::ZERO);
    assert_eq!(reference.block_name, "SAMPLE");
    assert!(app.tabs[test].history.undo_stack.is_empty());
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 1000,1000 8"}"#)["ok"],
        true
    );
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"BCLOSETESTBLOCK"}"#)["ok"],
        true
    );
    assert_eq!(app.active_tab, source);
    assert_eq!(app.tabs[source].scene.session.document, document);
    assert_eq!(app.tabs[source].history.undo_stack.len(), depth);
    assert_eq!(app.tabs[source].scene.view_state.camera.borrow().target, camera.target);
    assert!(app.active_modal.is_none());
    app.undo_steps(1);
    assert_eq!(
        app.tabs[source]
            .scene
            .session.document
            .entities_in_block("SAMPLE")
            .count(),
        1
    );
}

#[test]
fn block_test_initial_extents_include_dynamic_action_grips() {
    use crate::scene::{block_actions, block_distance_parameter as distance};

    let (mut app, source, _) = fixture();
    let definition = app.tabs[source]
        .active_block_edit_session()
        .unwrap()
        .br_handle;
    let line = app.tabs[source]
        .scene
        .session.document
        .block_records
        .get("SAMPLE")
        .unwrap()
        .entity_handles[0];
    let document = &mut app.tabs[source].scene.session.document;
    let parameter_handle = distance::create(
        document,
        definition,
        distance::Kind::Linear,
        Vector3::new(10., 20., 0.),
        Vector3::new(110., 20., 0.),
        Vector3::new(10., 22., 0.),
    )
    .unwrap();
    block_actions::create(
        document,
        definition,
        block_actions::Kind::Move,
        parameter_handle,
        &[line],
        glam::DVec3::new(10., 20., 0.),
    )
    .unwrap();

    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let session = app.tabs[test].block_test.as_ref().unwrap();
    let EntityType::Insert(insert) = app.tabs[test]
        .scene
        .session.document
        .get_entity(session.insert)
        .unwrap()
    else {
        panic!("Test Block reference missing")
    };
    let transform =
        crate::scene::render_graph::insert_transform(&app.tabs[test].scene.session.document, insert);
    let p = block_actions::all_parameters(&app.tabs[test].scene.session.document, definition)
        .into_iter()
        .find(|parameter| parameter.handle == parameter_handle)
        .expect("authored parameter missing");
    let value = block_actions::value(&app.tabs[test].scene.session.document, &p).unwrap();
    let grip = block_actions::v(transform.apply(block_actions::native(
        block_actions::grip_position(&p, value),
    )));
    let bounds = iced::Rectangle::with_size(iced::Size::new(1600., 900.));
    let projected = app.tabs[test]
        .scene
        .view_state.camera
        .borrow()
        .project(grip, bounds)
        .expect("dynamic grip should project");
    assert!(
        (0.0..=bounds.width).contains(&projected.x) && (0.0..=bounds.height).contains(&projected.y),
        "Test Block should initially frame the action grip: {projected:?}"
    );
}

#[test]
fn block_test_keytips_follow_context_and_offer_close() {
    let (mut app, source, _) = fixture();
    let tab_tip = |app: &OpenCADStudio, target: &str| {
        app.ribbon.keytips_json(false)["tips"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tip| tip["target"] == target)
    };
    app.ribbon.show_keytips(false);
    assert!(!tab_tip(&app, "block_test"));
    let _ = app.ribbon.keytip_type(Some("H"));
    assert!(tab_tip(&app, "LINE"));
    assert!(!tab_tip(&app, "BCLOSETESTBLOCK"));
    let _ = app.ribbon.hide_keytips();
    let _ = app.open_block_test(source);
    app.ribbon.show_keytips(false);
    assert_eq!(app.ribbon.keytips_json(false)["tab"], "draw");
    assert!(!tab_tip(&app, "block_test"));
    assert!(!tab_tip(&app, "block_editor"));
    let _ = app.ribbon.keytip_type(Some("H"));
    assert!(tab_tip(&app, "LINE"));
    assert!(tab_tip(&app, "Close"));
    assert!(tab_tip(&app, "BCLOSETESTBLOCK"));
    let _ = app.ribbon.keytip_type(Some("C"));
    let crate::ui::ribbon::KeyTipStep::Run(close) = app.ribbon.keytip_type(Some("T")) else {
        panic!("close key tip did not dispatch a ribbon action");
    };
    assert!(matches!(
        &close,
        Message::Ribbon(RibbonMsg::ToolClick { event: crate::modules::ModuleEvent::Command(command), .. })
            if command == "BCLOSETESTBLOCK"
    ));
    let _ = app.ribbon.hide_keytips();
    let _ = app.update(close);
    app.ribbon.show_keytips(false);
    assert!(!tab_tip(&app, "block_test"));
    assert!(tab_tip(&app, "block_editor"));
    assert_eq!(app.ribbon.keytips_json(false)["tab"], "block_editor");
    let _ = app.ribbon.keytip_type(Some("H"));
    assert!(!tab_tip(&app, "Close"));
    assert!(!tab_tip(&app, "BCLOSETESTBLOCK"));
    let _ = app.ribbon.hide_keytips();
}

#[test]
fn block_test_close_x_discards_dirty_edits_and_repeated_test_refreshes() {
    let (mut app, source, _) = fixture();
    let _ = app.open_block_test(source);
    let first = app.tabs[app.active_tab].id;
    let _ = app.open_block_test(app.active_tab);
    assert!(!app.tabs.iter().any(|tab| tab.id == first));
    assert_eq!(
        app.tabs
            .iter()
            .filter(|tab| tab.block_test.is_some())
            .count(),
        1
    );
    let i = app.active_tab;
    app.tabs[i].dirty = true;
    let _ = app.on_tab_close(i);
    assert_eq!(app.active_tab, source);
    assert!(app.pending.pending_close.is_none());
    assert!(app.active_modal.is_none());
}

#[test]
fn block_test_refuses_persistence_and_replacing_the_scratch_drawing() {
    let (mut app, source, _) = fixture();
    let _ = app.open_block_test(source);
    let test = app.active_tab;
    for command in [
        "SAVE",
        "QSAVE",
        "SAVEAS",
        "SAVEALL",
        "BSAVE",
        "BSAVEAS:OTHER",
        "BEDIT_OPEN:SAMPLE",
        "REFEDIT",
    ] {
        let request = serde_json::json!({"op":"run", "cmd":command});
        assert_eq!(
            app.automation_op(&request.to_string())["ok"],
            false,
            "{command}"
        );
    }
    assert_eq!(
        app.automation_op(r#"{"op":"save","path":"blocked-test.dwg"}"#)["ok"],
        false
    );
    assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], false);
    let _ = app.update(Message::Save(SaveMsg::File));
    let _ = app.update(Message::Save(SaveMsg::As));
    assert!(app.active_modal.is_none());
    assert_eq!(app.active_tab, test);
    assert!(app.tabs[test].current_path.is_none());
    assert!(app.file_jobs.active_save_jobs.is_empty());
    app.tabs[test].dirty = true;
    let _ = app.update(Message::AutoSave);
    assert!(app.file_jobs.active_save_jobs.is_empty());
}

#[test]
fn block_test_parent_close_cancel_keeps_test_and_discard_removes_it() {
    let (mut app, source, _) = fixture();
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 12,20 2"}"#);
    let _ = app.open_block_test(source);
    let test_id = app.tabs[app.active_tab].id;
    let _ = app.on_tab_close(source);
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
    let _ = app.update(Message::BlockEdit(BlockEditMsg::ChangesCancel));
    assert!(app.tabs.iter().any(|tab| tab.id == test_id));
    let _ = app.on_tab_close(source);
    let _ = app.update(Message::BlockEdit(BlockEditMsg::ChangesDiscard));
    assert!(!app.tabs.iter().any(|tab| tab.id == test_id));
    assert!(!app.tabs.iter().any(|tab| tab.block_test.is_some()));
}

#[test]
fn block_test_no_editor_is_refused() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let count = app.tabs.len();
    let _ = app.open_block_test(app.active_tab);
    assert_eq!(app.tabs.len(), count);
    assert!(app.command_line.last_error.is_some());
}

#[test]
fn block_test_reordering_before_its_source_keeps_close_targets_stable() {
    let (mut app, source, _) = fixture();
    let source_id = app.tabs[source].id;
    let _ = app.open_block_test(source);
    let test = app.active_tab;
    app.tabs.swap(source, test);
    app.active_tab = test;
    let _ = app.dispatch_command("BEDIT_DISCARD");
    assert!(!app.tabs.iter().any(|tab| tab.block_test.is_some()));
    assert_eq!(app.tabs[app.active_tab].id, source_id);
    assert!(app.tabs[app.active_tab].active_block_edit.is_none());
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn block_test_unsaved_visibility_states_work_without_changing_the_editor() {
    let (mut app, source, _) = fixture();
    let doc = &mut app.tabs[source].scene.session.document;
    let owner = doc.block_records.get("SAMPLE").unwrap().handle;
    let first = doc.block_records.get("SAMPLE").unwrap().entity_handles[0];
    let mut line = Line::from_points(Vector3::new(10.0, 23.0, 0.0), Vector3::new(15.0, 23.0, 0.0));
    line.common.owner_handle = owner;
    let second = doc.add_entity(EntityType::Line(line)).unwrap();
    let parameter = crate::scene::block_visibility::create(doc, owner, Vector3::ZERO).unwrap();
    crate::scene::block_visibility::add_state(doc, parameter, "Alternative", 0).unwrap();
    crate::scene::block_visibility::set_visible(doc, parameter, 0, &[second], false);
    crate::scene::block_visibility::set_visible(doc, parameter, 1, &[first], false);
    let original = app.tabs[source].scene.session.document.clone();
    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let doc = &app.tabs[test].scene.session.document;
    let model = doc.header.model_space_block_handle;
    let reference = doc
        .entities()
        .find(|e| e.common().owner_handle == model && matches!(e, EntityType::Insert(_)))
        .unwrap()
        .common()
        .handle;
    assert!(doc.dynamic_visibility_for_insert(reference).is_some());
    app.apply_visibility_state(reference, 1);
    app.finish_pending_history(test);
    let doc = &app.tabs[test].scene.session.document;
    let EntityType::Insert(insert) = doc.get_entity(reference).unwrap() else {
        unreachable!()
    };
    assert_ne!(insert.block_name, "SAMPLE");
    let visible: Vec<_> = doc
        .entities_in_block(&insert.block_name)
        .filter(|e| !e.common().invisible)
        .collect();
    assert_eq!(visible.len(), 1);
    let EntityType::Line(line) = visible[0] else {
        panic!("expected the alternative line")
    };
    assert_eq!(line.start.y, 23.0);
    assert_eq!(app.tabs[source].scene.session.document, original);
    app.block_dialogs.visibility_popup = Some(super::visibility::VisibilityPopup {
        insert_handle: reference,
        anchor: iced::Point::ORIGIN,
        items: vec!["Alternative".into()],
        current: Some(1),
    });
    let _ = app.close_block_test(test);
    assert!(app.block_dialogs.visibility_popup.is_none());
    assert_eq!(app.tabs[source].scene.session.document, original);
}

/// A door, a window frame and a cat in `SAMPLE`, edited in a block test, with
/// a `WindowHidden` state controlling only the frame. Returns the test tab,
/// its model-space reference and the hidden state's index.
fn visibility_reference() -> (OpenCADStudio, usize, Handle, usize) {
    let (mut app, source, _) = fixture();
    let doc = &mut app.tabs[source].scene.session.document;
    let owner = doc.block_records.get("SAMPLE").unwrap().handle;
    let mut frame = Line::from_points(Vector3::new(10.0, 21.0, 0.0), Vector3::new(15.0, 21.0, 0.0));
    frame.common.owner_handle = owner;
    let frame = doc.add_entity(EntityType::Line(frame)).unwrap();
    let mut cat = Line::from_points(Vector3::new(10.0, 22.0, 0.0), Vector3::new(15.0, 22.0, 0.0));
    cat.common.owner_handle = owner;
    doc.add_entity(EntityType::Line(cat)).unwrap();
    let parameter = crate::scene::block_visibility::create(doc, owner, Vector3::ZERO).unwrap();
    let hidden =
        crate::scene::block_visibility::add_state(doc, parameter, "WindowHidden", 0).unwrap();
    crate::scene::block_visibility::set_visible(doc, parameter, hidden, &[frame], false);

    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let model = app.tabs[test]
        .scene
        .session.document
        .header
        .model_space_block_handle;
    let reference = app.tabs[test]
        .scene
        .session.document
        .entities()
        .find(|e| e.common().owner_handle == model && matches!(e, EntityType::Insert(_)))
        .unwrap()
        .common()
        .handle;
    (app, test, reference, hidden)
}

/// The grip read lists the insertion point and the visibility chevron as
/// separate grips, and the insertion-point grip is the one that moves the whole
/// reference rather than stretching it.
#[test]
fn the_grip_read_separates_the_insertion_point_from_the_visibility_chevron() {
    use crate::scene::model::object::GripShape;
    let (mut app, test, reference, _) = visibility_reference();
    app.tabs[test].scene.select_entity(reference, true);
    app.refresh_selected_grips();
    let grips = &app.tabs[test].selected_grips;
    let base = grips
        .iter()
        .find(|grip| grip.shape == GripShape::Square)
        .expect("the insertion-point grip");
    assert!(
        base.is_midpoint,
        "dragging the insertion point moves the whole reference"
    );
    assert!(
        grips
            .iter()
            .any(|grip| grip.id == crate::app::visibility::VIS_GRIP_ID),
        "the visibility chevron is a grip of its own"
    );
    let mut ids: Vec<usize> = grips.iter().map(|grip| grip.id).collect();
    let total = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), total, "every grip has its own id: {grips:?}");
}

/// A member the definition itself hides is governed by no state, so choosing a
/// state on a reference leaves it hidden rather than painting it back in.
#[test]
fn block_visibility_state_leaves_a_definition_hidden_member_hidden() {
    use crate::scene::block_visibility;
    let (mut app, source, _) = fixture();
    let (shutter, hidden) = {
        let doc = &mut app.tabs[source].scene.session.document;
        let owner = doc.block_records.get("SAMPLE").unwrap().handle;
        let mut shutter =
            Line::from_points(Vector3::new(10.0, 24.0, 0.0), Vector3::new(15.0, 24.0, 0.0));
        shutter.common.owner_handle = owner;
        shutter.common.invisible = true;
        let shutter = doc.add_entity(EntityType::Line(shutter)).unwrap();
        let mut frame =
            Line::from_points(Vector3::new(10.0, 21.0, 0.0), Vector3::new(15.0, 21.0, 0.0));
        frame.common.owner_handle = owner;
        let frame = doc.add_entity(EntityType::Line(frame)).unwrap();
        let parameter = block_visibility::create(doc, owner, Vector3::ZERO).unwrap();
        let hidden = block_visibility::add_state(doc, parameter, "WindowHidden", 0).unwrap();
        block_visibility::set_visible(doc, parameter, hidden, &[frame], false);
        assert!(
            !block_visibility::parameter(doc, owner)
                .unwrap()
                .all_blocks
                .contains(&shutter),
            "the state set must not govern what the definition already hides"
        );
        (shutter, hidden)
    };

    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let reference = {
        let doc = &app.tabs[test].scene.session.document;
        let model = doc.header.model_space_block_handle;
        doc.entities()
            .find(|entity| {
                entity.common().owner_handle == model && matches!(entity, EntityType::Insert(_))
            })
            .unwrap()
            .common()
            .handle
    };
    app.apply_visibility_state(reference, hidden);
    app.finish_pending_history(test);

    let doc = &app.tabs[test].scene.session.document;
    let EntityType::Insert(insert) = doc.get_entity(reference).unwrap() else {
        unreachable!()
    };
    assert_ne!(
        insert.block_name, "SAMPLE",
        "the reference was never given its own copy, so no state was applied to it"
    );
    let shown: Vec<f64> = doc
        .entities_in_block(&insert.block_name)
        .filter(|entity| !entity.common().invisible)
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some(line.start.y),
            _ => None,
        })
        .collect();
    assert!(
        !shown.contains(&24.0),
        "choosing a state showed `{shutter:?}`, which the definition hides and the state never governs"
    );
    assert!(
        !shown.contains(&21.0),
        "the state has to hide the member it governs and does not list: {shown:?}"
    );
    assert!(
        shown.contains(&20.0),
        "an object the state governs and lists still has to show: {shown:?}"
    );
}

/// A state hides only the objects its parameter controls. A reference to the
/// definition keeps drawing the members the state never mentions.
#[test]
fn block_test_visibility_state_hides_only_the_controlled_member() {
    let (mut app, test, reference, hidden) = visibility_reference();
    app.apply_visibility_state(reference, hidden);
    app.finish_pending_history(test);

    let doc = &app.tabs[test].scene.session.document;
    let EntityType::Insert(insert) = doc.get_entity(reference).unwrap() else {
        unreachable!()
    };
    let mut visible: Vec<f64> = doc
        .entities_in_block(&insert.block_name)
        .filter(|entity| !entity.common().invisible)
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some(line.start.y),
            _ => None,
        })
        .collect();
    visible.sort_by(f64::total_cmp);
    assert_eq!(
        visible,
        vec![20.0, 22.0],
        "the door and the cat stay visible; only the window frame is hidden"
    );

    let Some(crate::scene::model::object::Property {
        value:
            crate::scene::model::object::PropValue::ChoiceWithTooltip {
                selected, options, ..
            },
        ..
    }) = OpenCADStudio::visibility_property(doc, reference)
    else {
        panic!("a visibility row for the reference")
    };
    assert_eq!(options, ["VisibilityState0", "WindowHidden"]);
    assert_eq!(selected, "WindowHidden");

    app.tabs[test].scene.select_entity(reference, true);
    app.tabs[test].selected_handle = Some(reference);
    app.refresh_visibility_grip([0.0, 0.0, 0.0]);
    assert_eq!(
        app.tabs[test]
            .visibility_grip
            .as_ref()
            .and_then(|grip| grip.current),
        Some(hidden),
        "the popup ticks the state the reference shows"
    );
}

/// The palette names the state once, on the editable `Visibility1` row; it
/// neither lists every state nor repeats the parameter name as a value.
#[test]
fn block_visibility_state_is_shown_once_as_the_editable_row() {
    let (mut app, test, reference, hidden) = visibility_reference();
    app.apply_visibility_state(reference, hidden);
    app.finish_pending_history(test);
    app.tabs[test].scene.select_entity(reference, true);
    app.tabs[test].selected_handle = Some(reference);
    app.refresh_properties();

    let rows: Vec<&crate::scene::model::object::Property> = app.tabs[test]
        .properties
        .sections
        .iter()
        .flat_map(|s| &s.props)
        .collect();
    let visibility: Vec<&&crate::scene::model::object::Property> = rows
        .iter()
        .filter(|row| row.field == "dyn_visibility")
        .collect();
    assert_eq!(visibility.len(), 1, "one row carries the state");
    assert!(
        matches!(&visibility[0].value, crate::scene::model::object::PropValue::ChoiceWithTooltip { selected, .. } if selected == "WindowHidden"),
        "the row shows the current state: {:?}",
        visibility[0].value
    );
    for label in ["Visibility", "Visibility states"] {
        assert!(
            !rows.iter().any(|row| row.label == label),
            "the palette repeats the state as '{label}'"
        );
    }
}

#[test]
fn block_test_lookup_choice_evaluates_temporary_reference_only() {
    use crate::scene::model::object::PropValue;
    use crate::scene::{block_actions, block_distance_parameter as distance, block_lookup};
    use document::objects::BlockLookupAction;

    let (mut app, source, _) = fixture();
    let definition = app.tabs[source]
        .active_block_edit_session()
        .unwrap()
        .br_handle;
    let line = app.tabs[source]
        .scene
        .session.document
        .block_records
        .get("SAMPLE")
        .unwrap()
        .entity_handles[0];
    let doc = &mut app.tabs[source].scene.session.document;
    let parameter = distance::create(
        doc,
        definition,
        distance::Kind::Linear,
        Vector3::new(10.0, 20.0, 0.0),
        Vector3::new(12.0, 20.0, 0.0),
        Vector3::new(10.0, 21.0, 0.0),
    )
    .unwrap();
    block_actions::create(
        doc,
        definition,
        block_actions::Kind::Move,
        parameter,
        &[line],
        glam::DVec3::new(10.0, 20.0, 0.0),
    )
    .unwrap();
    let lookup_parameter =
        block_lookup::create(doc, definition, Vector3::new(11.0, 21.0, 0.0)).unwrap();
    let mut table = block_lookup::empty_table(
        block_lookup::parameters(doc, definition)
            .into_iter()
            .find(|(handle, _)| *handle == lookup_parameter)
            .unwrap()
            .1,
    );
    table.columns.insert(
        0,
        block_lookup::properties(doc, definition)[0].column.clone(),
    );
    table.column_count = 2;
    table.row_count = 2;
    table.expressions = vec!["2".into(), "Small".into(), "4".into(), "Large".into()];
    block_lookup::apply_table(doc, definition, lookup_parameter, table).unwrap();

    let source_before = app.tabs[source].scene.session.document.clone();
    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let insert = app.tabs[test].block_test.as_ref().unwrap().insert;
    app.tabs[test].scene.session.selection_set.selected.insert(insert);
    app.tabs[test].selected_handle = Some(insert);
    app.refresh_properties();
    let lookup_property = app.tabs[test]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find(|property| property.field == "dyn_lookup")
        .expect("Test Block should expose the Lookup table choice");
    let PropValue::BlockChoice {
        key,
        selected,
        options,
        ..
    } = &lookup_property.value
    else {
        panic!("Lookup table property should be a choice")
    };
    assert_eq!(*selected, 0);
    assert_eq!(options, &["Small", "Large"]);

    let key = *key;
    let _ = app.update(super::Message::Prop(PropMsg::BlockChoice { key, index: 1 }));
    let EntityType::Insert(evaluated) = app.tabs[test].scene.session.document.get_entity(insert).unwrap()
    else {
        panic!("expected the temporary Test Block reference")
    };
    assert_ne!(evaluated.block_name, "SAMPLE");
    let member = app.tabs[test]
        .scene
        .session.document
        .block_records
        .get(&evaluated.block_name)
        .unwrap()
        .entity_handles[0];
    let EntityType::Line(line) = app.tabs[test].scene.session.document.get_entity(member).unwrap() else {
        panic!("expected the materialized line")
    };
    assert_eq!(line.start, Vector3::new(12.0, 20.0, 0.0));
    assert_eq!(line.end, Vector3::new(17.0, 20.0, 0.0));
    assert_eq!(app.tabs[source].scene.session.document, source_before);
    assert!(matches!(
        block_lookup::table(&app.tabs[test].scene.session.document, definition, lookup_parameter).unwrap(),
        Some((_, BlockLookupAction { row_count: 2, .. }))
    ));
}

/// The Test Block window keeps the definition's current visibility state and
/// lookup row on screen, and a pick from either widget changes only the
/// temporary reference.
#[test]
fn window_widgets_apply_visibility_and_lookup_to_the_reference() {
    use crate::scene::{block_actions, block_distance_parameter as distance, block_lookup};

    let (mut app, source, _) = fixture();
    let definition = app.tabs[source]
        .active_block_edit_session()
        .unwrap()
        .br_handle;
    let line = app.tabs[source]
        .scene
        .session.document
        .block_records
        .get("SAMPLE")
        .unwrap()
        .entity_handles[0];
    let doc = &mut app.tabs[source].scene.session.document;
    let mut frame = Line::from_points(Vector3::new(10.0, 21.0, 0.0), Vector3::new(15.0, 21.0, 0.0));
    frame.common.owner_handle = definition;
    let frame = doc.add_entity(EntityType::Line(frame)).unwrap();
    let visibility =
        crate::scene::block_visibility::create(doc, definition, Vector3::ZERO).unwrap();
    let hidden =
        crate::scene::block_visibility::add_state(doc, visibility, "WindowHidden", 0).unwrap();
    crate::scene::block_visibility::set_visible(doc, visibility, hidden, &[frame], false);
    let parameter = distance::create(
        doc,
        definition,
        distance::Kind::Linear,
        Vector3::new(10.0, 20.0, 0.0),
        Vector3::new(12.0, 20.0, 0.0),
        Vector3::new(10.0, 21.0, 0.0),
    )
    .unwrap();
    block_actions::create(
        doc,
        definition,
        block_actions::Kind::Move,
        parameter,
        &[line],
        glam::DVec3::new(10.0, 20.0, 0.0),
    )
    .unwrap();
    let lookup = block_lookup::create(doc, definition, Vector3::new(11.0, 21.0, 0.0)).unwrap();
    let mut table = block_lookup::empty_table(
        block_lookup::parameters(doc, definition)
            .into_iter()
            .find(|(handle, _)| *handle == lookup)
            .unwrap()
            .1,
    );
    table.columns.insert(
        0,
        block_lookup::properties(doc, definition)[0].column.clone(),
    );
    table.column_count = 2;
    table.row_count = 2;
    table.expressions = vec!["2".into(), "Small".into(), "4".into(), "Large".into()];
    block_lookup::apply_table(doc, definition, lookup, table).unwrap();

    let original = app.tabs[source].scene.session.document.clone();
    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let reference = app.tabs[test].block_test.as_ref().unwrap().insert;

    assert!(
        app.test_block_widgets(source).is_none(),
        "a drawing tab has no Test Block widgets"
    );
    let widgets = app
        .test_block_widgets(test)
        .expect("the Test Block window shows its widgets");
    let vis = widgets.visibility.expect("visibility widget");
    assert_eq!(vis.items, ["VisibilityState0", "WindowHidden"]);
    assert_eq!(vis.current, Some(0));
    let lookup_widget = widgets.lookup.expect("lookup widget");
    assert_eq!(lookup_widget.items, ["Small", "Large"]);
    assert_eq!(lookup_widget.current, Some(0));

    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(hidden)));
    assert_eq!(
        app.test_block_widgets(test)
            .unwrap()
            .visibility
            .unwrap()
            .current,
        Some(hidden)
    );
    assert_eq!(app.tabs[source].scene.session.document, original);

    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(1)));
    assert_eq!(
        app.test_block_widgets(test)
            .unwrap()
            .lookup
            .unwrap()
            .current,
        Some(1)
    );
    let EntityType::Insert(insert) = app.tabs[test].scene.session.document.get_entity(reference).unwrap()
    else {
        panic!("expected the temporary Test Block reference")
    };
    let member = app.tabs[test]
        .scene
        .session.document
        .block_records
        .get(&insert.block_name)
        .unwrap()
        .entity_handles[0];
    let EntityType::Line(line) = app.tabs[test].scene.session.document.get_entity(member).unwrap() else {
        panic!("expected the materialized line")
    };
    assert_eq!(line.start, Vector3::new(12.0, 20.0, 0.0));
    assert_eq!(line.end, Vector3::new(17.0, 20.0, 0.0));
    assert_eq!(
        app.tabs[test]
            .scene
            .session.document
            .entities_in_block(&insert.block_name)
            .filter(|entity| entity.common().invisible)
            .count(),
        1,
        "the lookup pick keeps the hidden member hidden"
    );
    assert_eq!(app.tabs[source].scene.session.document, original);

    // Picks routed while a drawing tab is in front must not touch either the
    // source drawing or the Test Block window.
    let test_before = app.tabs[test].scene.session.document.clone();
    app.active_tab = source;
    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(0)));
    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(0)));
    assert_eq!(app.tabs[test].scene.session.document, test_before);
    assert_eq!(app.tabs[source].scene.session.document, original);
    app.active_tab = test;

    // The floating lists live in the active viewport, so laying the whole
    // window out with the Test Block tab in front must show both current
    // values.
    let mut simulator = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(1280.0, 800.0),
        app.view_main(),
    );
    for id in ["test-block-visibility", "test-block-lookup"] {
        let target = simulator
            .find(iced::widget::Id::new(id))
            .unwrap_or_else(|_| panic!("the Test Block window lays out the {id} widget"));
        let bounds = target
            .visible_bounds()
            .unwrap_or_else(|| panic!("{id} is not clipped away"));
        assert!(
            bounds.width > 0.0 && bounds.height > 0.0,
            "{id} occupies space"
        );
        assert!(
            bounds.x >= 0.0 && bounds.x + bounds.width <= 1280.0,
            "{id} stays inside the window"
        );
        assert!(
            bounds.y + bounds.height <= 800.0 - 34.0,
            "{id} sits above the command line"
        );
    }
}

/// A widget pick routed while a drawing tab is in front changes nothing.
#[test]
fn widget_picks_on_a_drawing_tab_do_nothing() {
    let (mut app, source, _) = fixture();
    let before = app.tabs[source].scene.session.document.clone();
    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(0)));
    let _ = app.update(Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(0)));
    assert_eq!(app.tabs[source].scene.session.document, before);
    assert!(app.tabs[source].block_test.is_none());
}

#[test]
fn block_test_attributes_use_defaults_and_the_stored_base_point() {
    use document::entities::AttributeDefinition;
    let (mut app, source, _) = fixture();
    let doc = &mut app.tabs[source].scene.session.document;
    let owner = doc.block_records.get("SAMPLE").unwrap().handle;
    let mut attribute = AttributeDefinition::new("TAG".into(), "Value".into(), "default".into());
    attribute.insertion_point = Vector3::new(12.0, 23.0, 0.0);
    attribute.common.owner_handle = owner;
    let definition = doc
        .add_entity(EntityType::AttributeDefinition(attribute))
        .unwrap();
    let mut fixed = AttributeDefinition::new("FIXED".into(), "Fixed".into(), "always".into());
    fixed.insertion_point = Vector3::new(12.0, 24.0, 0.0);
    fixed.common.owner_handle = owner;
    fixed.flags.constant = true;
    doc.add_entity(EntityType::AttributeDefinition(fixed))
        .unwrap();
    let _ = app.open_block_test(source);
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let model = doc.header.model_space_block_handle;
    let insert = doc
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.common.owner_handle == model => Some(insert),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        insert.attributes.len(),
        2,
        "a constant attribute is never asked for, but it still belongs to the reference"
    );
    let attribute = insert
        .attributes
        .iter()
        .find(|attribute| attribute.tag == "TAG")
        .expect("the ordinary attribute");
    assert_eq!(attribute.value, "default");
    assert_eq!(attribute.insertion_point, Vector3::new(2.0, 3.0, 0.0));
    assert_eq!(attribute.attdef_handle, definition);
    assert!(!attribute.common.handle.is_null());
    assert_eq!(attribute.common.owner_handle, insert.common.handle);
    let fixed = insert
        .attributes
        .iter()
        .find(|attribute| attribute.tag == "FIXED")
        .expect("the constant attribute");
    assert_eq!(fixed.value, "always");
}

#[test]
fn block_test_close_others_discards_the_test_without_prompting() {
    let (mut app, source, _) = fixture();
    let _ = app.open_block_test(source);
    app.tabs[app.active_tab].dirty = true;
    let test = app.tabs[app.active_tab].id;
    let _ = app.update(Message::DocTab(DocTabMsg::CloseOthers(source)));
    assert!(!app.tabs.iter().any(|tab| tab.id == test));
    assert!(app.active_modal.is_none());
    assert!(app.tabs[source].active_block_edit.is_some());
}

/// A Test Block whose properties panel carries a live Lookup choice row.
fn lookup_choice_tab() -> (OpenCADStudio, usize) {
    use crate::scene::{block_actions, block_distance_parameter as distance, block_lookup};

    let (mut app, source, _) = fixture();
    let definition = app.tabs[source]
        .active_block_edit_session()
        .unwrap()
        .br_handle;
    let line = app.tabs[source]
        .scene
        .session.document
        .block_records
        .get("SAMPLE")
        .unwrap()
        .entity_handles[0];
    let doc = &mut app.tabs[source].scene.session.document;
    let parameter = distance::create(
        doc,
        definition,
        distance::Kind::Linear,
        Vector3::new(10.0, 20.0, 0.0),
        Vector3::new(12.0, 20.0, 0.0),
        Vector3::new(10.0, 21.0, 0.0),
    )
    .unwrap();
    block_actions::create(
        doc,
        definition,
        block_actions::Kind::Move,
        parameter,
        &[line],
        glam::DVec3::new(10.0, 20.0, 0.0),
    )
    .unwrap();
    let lookup_parameter =
        block_lookup::create(doc, definition, Vector3::new(11.0, 21.0, 0.0)).unwrap();
    let mut table = block_lookup::empty_table(
        block_lookup::parameters(doc, definition)
            .into_iter()
            .find(|(handle, _)| *handle == lookup_parameter)
            .unwrap()
            .1,
    );
    table.columns.insert(
        0,
        block_lookup::properties(doc, definition)[0].column.clone(),
    );
    table.column_count = 2;
    table.row_count = 2;
    table.expressions = vec!["2".into(), "Small".into(), "4".into(), "Large".into()];
    block_lookup::apply_table(doc, definition, lookup_parameter, table).unwrap();

    let _ = app.open_block_test(source);
    let test = app.active_tab;
    let insert = app.tabs[test].block_test.as_ref().unwrap().insert;
    app.tabs[test].scene.session.selection_set.selected.insert(insert);
    app.tabs[test].selected_handle = Some(insert);
    app.refresh_properties();
    (app, test)
}

fn lookup_choice_key(
    app: &OpenCADStudio,
    tab: usize,
) -> crate::scene::model::object::BlockParameterKey {
    use crate::scene::model::object::PropValue;
    app.tabs[tab]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find_map(|property| match &property.value {
            PropValue::BlockChoice { key, .. } => Some(*key),
            _ => None,
        })
        .expect("the Test Block exposes a Lookup choice")
}

fn open_lookup_list(
    app: &mut OpenCADStudio,
    tab: usize,
) -> crate::scene::model::object::BlockParameterKey {
    let key = lookup_choice_key(app, tab);
    let _ = app.update(Message::Prop(PropMsg::BlockPickerToggle { key, quick: false }));
    assert_eq!(
        app.tabs[tab].properties.open_block_picker,
        Some((key, false))
    );
    key
}

#[test]
fn dynamic_value_list_stays_open_across_a_rebuild_of_the_same_rows() {
    let (mut app, test) = lookup_choice_tab();
    let key = open_lookup_list(&mut app, test);
    app.refresh_properties();
    assert_eq!(
        app.tabs[test].properties.open_block_picker,
        Some((key, false))
    );
}

#[test]
fn dynamic_value_list_closes_when_its_row_leaves_the_panel() {
    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    app.tabs[test].scene.session.selection_set.selected.clear();
    app.tabs[test].selected_handle = None;
    app.refresh_properties();
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
}

#[test]
fn switching_tabs_closes_the_dynamic_value_list() {
    let (mut app, test) = lookup_choice_tab();
    assert!(
        app.tabs.len() > 1,
        "the Test Block lives beside its drawing"
    );
    open_lookup_list(&mut app, test);
    let other = (test + 1) % app.tabs.len();
    let _ = app.update(Message::Tab(TabMsg::Switch(other)));
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
}

/// A flag naming a row that no longer exists must not survive just because
/// another dynamic row is still on the panel.
#[test]
fn a_list_whose_row_is_gone_closes_even_when_other_choices_remain() {
    let (mut app, test) = lookup_choice_tab();
    let real = lookup_choice_key(&app, test);
    let stale = crate::scene::model::object::BlockParameterKey {
        parameter: document::Handle::new(0x7fff),
        ..real
    };
    let _ = app.update(Message::Prop(PropMsg::BlockPickerToggle {
        key: stale,
        quick: false,
    }));
    app.refresh_properties();
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
}

/// Picking a value closes the list on both surfaces and by remount, since the
/// selection can arrive from a picker that is not the one on screen.
#[test]
fn choosing_a_row_closes_the_list() {
    let (mut app, test) = lookup_choice_tab();
    let key = open_lookup_list(&mut app, test);
    let _ = app.update(Message::Prop(PropMsg::BlockChoice { key, index: 1 }));
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
    let value = app.tabs[test]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find_map(|property| match &property.value {
            crate::scene::model::object::PropValue::BlockChoice {
                selected, options, ..
            } => Some(options.get(*selected).cloned()),
            _ => None,
        });
    assert_eq!(value.flatten().as_deref(), Some("Large"));
}

/// The overlay sees the Escape first and reports it as a dismissal; the global
/// shortcut repeats the same keypress a moment later. The repeat must not clear
/// the selection the list was opened for.
#[test]
fn the_overlay_escape_is_not_repeated_onto_the_selection() {
    let (mut app, test) = lookup_choice_tab();
    let key = open_lookup_list(&mut app, test);
    let _ = app.update(Message::Prop(PropMsg::BlockPickerDismiss { key, quick: false }));
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(!app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// A list whose panel is hidden is not on screen; its guard must let the keys
/// through instead of swallowing them with nothing to close.
#[test]
fn a_hidden_properties_panel_does_not_swallow_escape() {
    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    app.panels_shown.show_properties = false;
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// The same rule for the Quick Properties copy, whose visibility is its own
/// toggle rather than the dock's.
#[test]
fn a_hidden_quick_properties_copy_does_not_swallow_escape() {
    let (mut app, test) = lookup_choice_tab();
    let key = lookup_choice_key(&app, test);
    let _ = app.update(Message::Prop(PropMsg::BlockPickerToggle { key, quick: true }));
    assert_eq!(
        app.tabs[test].properties.open_block_picker,
        Some((key, true))
    );
    assert!(!app.prefs.quick_properties);
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// A pallet on a collapsed auto-hiding edge is not painted; its open list
/// must not keep the guard swallowing keys.
#[test]
fn a_collapsed_auto_hiding_edge_does_not_swallow_escape() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};

    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    assert!(app.dock_ui.dock.edge_auto_hide(DockSide::Left));
    assert_eq!(app.dock_ui.dock_peek, None);
    assert!(!app.dock_edge_expanded(DockSide::Left));
    assert!(
        app.tabs[test].properties.open_block_picker.is_some(),
        "the list is still open, so the guard is what lets the key through"
    );

    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// The same edge, expanded by a hover, draws its pallet again; its open list
/// keeps the keys.
#[test]
fn an_expanded_auto_hiding_edge_still_owns_its_list_keys() {
    use crate::ui::dock::{DockMsg, PanelId};

    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    let _ = app.on_dock(DockMsg::Hover(PanelId::Properties));
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert_eq!(app.dock_ui.dock_peek, Some(PanelId::Properties));

    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert_eq!(app.tabs[test].properties.open_block_picker, None);
    assert!(!app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// A docked group behind another group's tab is not painted either, so its
/// open list lets the keys through.
#[test]
fn a_list_behind_another_group_tab_does_not_swallow_escape() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, PanelId};

    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    app.panels_shown.show_block_palette = true;
    app.dock_ui.dock.left.push(DockGroup::single(PanelId::BlockPalette));
    assert!(app.dock_ui.dock.show_group(DockSide::Left, 1));
    assert!(app.dock_panel_visible(PanelId::Properties));
    assert!(!app.dock_panel_on_screen(PanelId::Properties));

    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// A floating pallet collapsed by its own toggle is not painted; its open
/// list must let the keys through like any other tucked-away panel.
#[test]
fn a_collapsed_floating_properties_pallet_does_not_swallow_escape() {
    use crate::ui::dock::{DockMsg, FloatPanel, PanelId};

    let (mut app, test) = lookup_choice_tab();
    open_lookup_list(&mut app, test);
    assert!(app.dock_ui.dock.float(FloatPanel::new(
        PanelId::Properties,
        40.0,
        40.0,
        240.0,
        400.0
    )));
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    assert!(app.dock_ui.dock.auto_collapse(PanelId::Properties));
    assert_eq!(app.dock_ui.dock_peek, None);
    assert!(!app.dock_panel_on_screen(PanelId::Properties));

    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.tabs[test].scene.session.selection_set.selected.is_empty());
}

/// Quick Properties switched off in Drafting Settings takes its list with it,
/// so switching it back on shows a closed panel rather than the list that was
/// open before the panel went away.
#[test]
fn drafting_settings_drops_a_quick_properties_list_with_the_panel() {
    use crate::ui::window::drafting_settings::DraftingSettingsState;

    let (mut app, test) = lookup_choice_tab();
    app.prefs.quick_properties = true;
    let key = lookup_choice_key(&app, test);
    let _ = app.update(Message::Prop(PropMsg::BlockPickerToggle { key, quick: true }));
    assert_eq!(
        app.tabs[test].properties.open_block_picker,
        Some((key, true))
    );

    let mut state = crate::app::drafting_settings::drafting_settings_from_app(&app);
    state.quick_props_on = false;
    app.drafting_settings.drafting_settings_state = Some(state);
    assert!(app.apply_drafting_settings());
    assert_eq!(
        app.tabs[test].properties.open_block_picker, None,
        "the list goes with the panel that showed it"
    );

    let mut state = crate::app::drafting_settings::drafting_settings_from_app(&app);
    state.quick_props_on = true;
    app.drafting_settings.drafting_settings_state = Some(state);
    assert!(app.apply_drafting_settings());
    assert_eq!(
        app.tabs[test].properties.open_block_picker, None,
        "restoring the panel must not revive the old list"
    );
}

/// A plain choice list on the Quick Properties copy goes with the panel in
/// the same way as a block picker.
#[test]
fn drafting_settings_drops_a_quick_choice_list_with_the_panel() {
    use crate::ui::window::drafting_settings::DraftingSettingsState;

    let (mut app, test) = lookup_choice_tab();
    app.prefs.quick_properties = true;
    let _ = app.update(Message::Prop(PropMsg::ChoiceToggle {
        field: "bedit_units",
        quick: true,
    }));
    assert_eq!(
        app.tabs[test].properties.open_choice,
        Some(("bedit_units", true))
    );

    let mut state = crate::app::drafting_settings::drafting_settings_from_app(&app);
    state.quick_props_on = false;
    app.drafting_settings.drafting_settings_state = Some(state);
    assert!(app.apply_drafting_settings());
    assert_eq!(
        app.tabs[test].properties.open_choice, None,
        "the choice list goes with the panel that showed it"
    );
}

/// Switching Quick Properties off leaves the docked Properties panel alone,
/// so a list open there stays open.
#[test]
fn drafting_settings_keeps_the_docked_list_when_quick_properties_goes_off() {
    use crate::ui::window::drafting_settings::DraftingSettingsState;

    let (mut app, test) = lookup_choice_tab();
    let key = open_lookup_list(&mut app, test);
    app.prefs.quick_properties = true;

    let mut state = crate::app::drafting_settings::drafting_settings_from_app(&app);
    state.quick_props_on = false;
    app.drafting_settings.drafting_settings_state = Some(state);
    assert!(app.apply_drafting_settings());
    assert_eq!(
        app.tabs[test].properties.open_block_picker,
        Some((key, false)),
        "the docked panel is still on screen with its list"
    );
}
