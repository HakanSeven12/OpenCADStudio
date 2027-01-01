use super::*;
use crate::app::OpenCADStudio;
use document::entities::Line;
use document::types::Vector3;
use document::EntityType;

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

/// A foreign document: the fresh scene's document plus one model-space LINE.
fn foreign_doc(app: &OpenCADStudio) -> document::Document {
    let mut doc = app.tabs[app.active_tab].scene.session.document.clone();
    let model_br = doc
        .objects
        .values()
        .find_map(|o| {
            if let document::objects::ObjectType::Layout(l) = o {
                (l.name == "Model" && !l.block_record.is_null()).then_some(l.block_record)
            } else {
                None
            }
        })
        .or_else(|| doc.block_records.get("*Model_Space").map(|br| br.handle))
        .expect("fresh document has a model-space block record");
    let mut line = Line::new();
    line.common.owner_handle = model_br;
    line.start = Vector3::new(0.0, 0.0, 0.0);
    line.end = Vector3::new(100.0, 50.0, 0.0);
    doc.add_entity(EntityType::Line(line)).unwrap();
    doc
}

#[test]
fn import_document_as_block_defines_block() {
    let mut app = fresh();
    let doc = foreign_doc(&app);
    let name = app
        .import_document_as_block(doc, "Fixture".to_string())
        .unwrap();
    assert_eq!(name, "Fixture");
    assert!(app.tabs[app.active_tab]
        .scene
        .session.document
        .block_records
        .get("Fixture")
        .is_some());
}

#[test]
fn import_document_as_block_merges_source_only_layer() {
    use document::tables::Layer;

    let mut app = fresh();
    let mut doc = foreign_doc(&app);
    let mut layer = Layer::new("Imported Fixtures");
    layer.handle = doc.allocate_handle();
    doc.layers.add(layer).unwrap();
    let model = doc
        .objects
        .values()
        .find_map(|o| match o {
            document::objects::ObjectType::Layout(l) if l.name == "Model" => {
                Some(l.block_record)
            }
            _ => None,
        })
        .unwrap();
    let line = doc
        .entities_mut()
        .find(|entity| entity.common().owner_handle == model)
        .unwrap();
    line.common_mut().layer = "Imported Fixtures".to_string();

    app.import_document_as_block(doc, "Fixture".to_string())
        .unwrap();
    assert!(app.tabs[app.active_tab]
        .scene
        .session.document
        .layers
        .contains("Imported Fixtures"));
}

/// Inserting a drawing brings every layer of it, also those nothing is
/// drawn on yet, with their state and the linetype they name; layers of
/// the drawing's xrefs stay behind, and a layer the destination already
/// has keeps the destination's settings.
#[test]
fn import_document_as_block_brings_every_layer() {
    use document::tables::{Layer, LineType};

    let mut app = fresh();
    let i = app.active_tab;
    let mut doc = foreign_doc(&app);
    let mut dashed = LineType::new("OCS_TEST_DASHED");
    dashed.handle = doc.allocate_handle();
    let _ = doc.line_types.add(dashed);
    let mut empty = Layer::new("Empty Frozen");
    empty.handle = doc.allocate_handle();
    empty.flags.frozen = true;
    empty.line_type = "OCS_TEST_DASHED".to_string();
    doc.layers.add(empty).unwrap();
    let mut xref = Layer::new("Site|Walls");
    xref.handle = doc.allocate_handle();
    xref.flags.xref_dependent = true;
    doc.layers.add(xref).unwrap();
    let mut shared = Layer::new("Shared");
    shared.handle = doc.allocate_handle();
    shared.flags.frozen = true;
    doc.layers.add(shared).unwrap();
    let mut own = Layer::new("Shared");
    own.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.layers.add(own).unwrap();

    app.import_document_as_block(doc, "Fixture".to_string())
        .unwrap();
    let dest = &app.tabs[i].scene.session.document;
    let layer = dest.layers.get("Empty Frozen").expect("the empty layer comes along");
    assert!(layer.flags.frozen, "with its state");
    assert!(
        dest.line_types.contains("OCS_TEST_DASHED"),
        "the layer's linetype comes with it"
    );
    assert!(!dest.layers.contains("Site|Walls"), "xref layers stay behind");
    assert!(
        !dest.layers.get("Shared").unwrap().flags.frozen,
        "an existing layer keeps the destination's settings"
    );
}

/// A foreign document whose model space INSERTs a `Fixture` block, whose
/// definition itself INSERTs a `Door` block — so the imported `Door` is a
/// *nested dependency*, not a top-level entity. The `Door` in this file is
/// unrelated to any `Door` in the destination drawing.
fn nested_foreign_doc(app: &OpenCADStudio) -> document::Document {
    use document::entities::Insert;
    use document::tables::BlockRecord;
    use document::Handle;
    let mut doc = foreign_doc(app);

    // "Door" block definition: one LINE of geometry.
    let door_h = Handle::new(doc.next_handle());
    let mut door_br = BlockRecord::new("Door");
    door_br.handle = door_h;
    doc.block_records.add(door_br).unwrap();
    let mut door_line = Line::new();
    door_line.start = Vector3::new(0.0, 0.0, 0.0);
    door_line.end = Vector3::new(5.0, 0.0, 0.0);
    door_line.common.owner_handle = door_h;
    doc.add_entity(EntityType::Line(door_line)).unwrap();

    // "Fixture" block definition: INSERTs the nested "Door".
    let fixture_h = Handle::new(doc.next_handle());
    let mut fixture_br = BlockRecord::new("Fixture");
    fixture_br.handle = fixture_h;
    doc.block_records.add(fixture_br).unwrap();
    let mut nested = Insert::new("Door", Vector3::new(2.0, 0.0, 0.0));
    nested.common.owner_handle = fixture_h;
    doc.add_entity(EntityType::Insert(Box::new(nested))).unwrap();

    // Model space references the fixture so the import captures it.
    let model_br = doc
        .objects
        .values()
        .find_map(|o| {
            if let document::objects::ObjectType::Layout(l) = o {
                (l.name == "Model" && !l.block_record.is_null()).then_some(l.block_record)
            } else {
                None
            }
        })
        .or_else(|| doc.block_records.get("*Model_Space").map(|br| br.handle))
        .expect("fresh document has a model-space block record");
    let mut top = Insert::new("Fixture", Vector3::new(0.0, 0.0, 0.0));
    top.common.owner_handle = model_br;
    doc.add_entity(EntityType::Insert(Box::new(top))).unwrap();

    doc
}

/// The nested-INSERT's block name inside a defined block record.
fn nested_insert_target(doc: &document::Document, block: &str) -> Option<String> {
    let br = doc.block_records.get(block)?;
    br.entity_handles
        .iter()
        .find_map(|h| match doc.get_entity(*h)? {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        })
}

/// A foreign document whose model space INSERTs a `Fixture` block whose
/// definition INSERTs `Door (2)`, whose definition in turn INSERTs `Door`.
/// The file therefore carries *both* `Door` and `Door (2)` as nested deps.
fn doubly_nested_foreign_doc(app: &OpenCADStudio) -> document::Document {
    use document::entities::Insert;
    use document::tables::BlockRecord;
    use document::Handle;
    let mut doc = foreign_doc(app);

    let door_h = Handle::new(doc.next_handle());
    let mut door_br = BlockRecord::new("Door");
    door_br.handle = door_h;
    doc.block_records.add(door_br).unwrap();
    let mut door_line = Line::new();
    door_line.start = Vector3::new(0.0, 0.0, 0.0);
    door_line.end = Vector3::new(5.0, 0.0, 0.0);
    door_line.common.owner_handle = door_h;
    doc.add_entity(EntityType::Line(door_line)).unwrap();

    let door2_h = Handle::new(doc.next_handle());
    let mut door2_br = BlockRecord::new("Door (2)");
    door2_br.handle = door2_h;
    doc.block_records.add(door2_br).unwrap();
    let mut mid = Insert::new("Door", Vector3::ZERO);
    mid.common.owner_handle = door2_h;
    doc.add_entity(EntityType::Insert(Box::new(mid))).unwrap();

    let fixture_h = Handle::new(doc.next_handle());
    let mut fixture_br = BlockRecord::new("Fixture");
    fixture_br.handle = fixture_h;
    doc.block_records.add(fixture_br).unwrap();
    let mut nested = Insert::new("Door (2)", Vector3::new(2.0, 0.0, 0.0));
    nested.common.owner_handle = fixture_h;
    doc.add_entity(EntityType::Insert(Box::new(nested))).unwrap();

    let model_br = doc
        .objects
        .values()
        .find_map(|o| {
            if let document::objects::ObjectType::Layout(l) = o {
                (l.name == "Model" && !l.block_record.is_null()).then_some(l.block_record)
            } else {
                None
            }
        })
        .or_else(|| doc.block_records.get("*Model_Space").map(|br| br.handle))
        .expect("fresh document has a model-space block record");
    let mut top = Insert::new("Fixture", Vector3::new(0.0, 0.0, 0.0));
    top.common.owner_handle = model_br;
    doc.add_entity(EntityType::Insert(Box::new(top))).unwrap();

    doc
}

#[test]
fn import_reserves_source_names_so_nested_deps_cannot_collide() {
    let mut app = fresh();
    let i = app.active_tab;
    // Source file itself carries "Door" and "Door (2)"; destination already
    // has "Door". The imported "Door" must land on "Door (3)" — NOT steal
    // "Door (2)", which the source file reserves for its own definition.
    let doc = doubly_nested_foreign_doc(&app);
    let mut dest_door = Line::new();
    dest_door.start = Vector3::new(0.0, 0.0, 0.0);
    dest_door.end = Vector3::new(3.0, 3.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![EntityType::Line(dest_door)],
            "Door",
            glam::DVec3::ZERO,
        )
        .unwrap();

    let _ = app
        .import_document_as_block(doc, "Imported".to_string())
        .unwrap();
    let doc = &app.tabs[i].scene.session.document;
    // The file's own "Door (2)" is kept intact and targets the file's
    // renamed "Door" (now "Door (3)" — "Door (2)" was taken by the source).
    assert_eq!(
        nested_insert_target(doc, "Door (2)"),
        Some("Door (3)".to_string())
    );
    // The file's plain "Door" got bumped to "Door (3)" so both stay distinct.
    assert!(
        doc.block_records.get("Door").is_some(),
        "destination Door preserved"
    );
    assert!(
        doc.block_records.get("Door (2)").is_some(),
        "source Door (2) preserved under its own name"
    );
    assert!(
        doc.block_records.get("Door (3)").is_some(),
        "source Door renamed to Door (3), not Door (2)"
    );
    assert_eq!(
        nested_insert_target(doc, "Fixture"),
        Some("Door (2)".to_string())
    );
}

#[test]
fn import_nested_block_collision_preserves_both_definitions() {
    let mut app = fresh();
    let i = app.active_tab;
    // Build the foreign document from the pristine scene first, so its
    // nested "Door" is genuinely distinct from the destination's.
    let doc = nested_foreign_doc(&app);
    // Destination drawing already has its own, unrelated "Door" block.
    let mut dest_door = Line::new();
    dest_door.start = Vector3::new(0.0, 0.0, 0.0);
    dest_door.end = Vector3::new(3.0, 3.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![EntityType::Line(dest_door)],
            "Door",
            glam::DVec3::ZERO,
        )
        .unwrap();

    let name = app
        .import_document_as_block(doc, "Imported".to_string())
        .unwrap();
    assert_eq!(name, "Imported");

    let doc = &app.tabs[i].scene.session.document;
    // Both definitions survive: the destination's original and the imported one.
    assert!(
        doc.block_records.get("Door").is_some(),
        "destination's own Door must be preserved"
    );
    assert!(
        doc.block_records.get("Door (2)").is_some(),
        "imported nested Door must be renamed to Door (2)"
    );
    // The imported Fixture's nested INSERT must point at the imported Door (2),
    // not silently resolve to the destination's unrelated Door.
    assert_eq!(
        nested_insert_target(doc, "Fixture"),
        Some("Door (2)".to_string()),
        "Fixture must reference the renamed imported Door, not the destination's"
    );
    assert_eq!(
        nested_insert_target(doc, "Door (2)"),
        None,
        "imported Door (2) has no nested INSERTs"
    );
}

/// #6308: a drawing named after the dynamic block it holds one reference
/// to gives that block, states included, again and again.
#[test]
fn a_drawing_of_one_reference_to_its_own_block_gives_that_block() {
    let mut source = fresh();
    let i = source.active_tab;
    let scene = &mut source.tabs[i].scene;
    let lines = [1.0, 2.0].map(|x| {
        EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(x, 0.0, 0.0)))
    });
    scene.define_block_from_owned_entities(lines.into(), "bed", glam::DVec3::ZERO).unwrap();
    let definition = scene.session.document.block_records.get("bed").unwrap().handle;
    crate::scene::block_visibility::create(&mut scene.session.document, definition, Vector3::ZERO)
        .unwrap();
    let insert = document::entities::Insert::new("bed".to_string(), Vector3::new(76.0, 188.0, 0.0));
    let insert = scene.add_entity(EntityType::Insert(Box::new(insert)));
    scene.visibility_representation(insert).expect("the reference shows its own copy");
    let file = scene.session.document.clone();

    let mut app = fresh();
    let i = app.active_tab;
    for (file_name, name) in [("bed", "bed"), ("bed", "bed (2)"), ("abc", "abc")] {
        assert_eq!(app.import_document_as_block(file.clone(), file_name.into()).unwrap(), name);
        let doc = &app.tabs[i].scene.session.document;
        let record = doc.block_records.get(name).unwrap().handle;
        assert!(crate::scene::block_visibility::parameter(doc, record).is_some(), "{name}");
        assert_eq!(crate::scene::block_authoring::members(doc, record).len(), 2, "{name}");
    }
}

/// #6308: a drawing named like a block nested in it comes in, the nested
/// block under another name.
#[test]
fn a_drawing_named_like_its_nested_block_keeps_both() {
    let mut app = fresh();
    let doc = nested_foreign_doc(&app);
    assert_eq!(app.import_document_as_block(doc, "fixture".into()).unwrap(), "fixture");
    let doc = &app.tabs[app.active_tab].scene.session.document;
    assert_eq!(nested_insert_target(doc, "fixture"), Some("Fixture (2)".to_string()));
    assert_eq!(nested_insert_target(doc, "Fixture (2)"), Some("Door".to_string()));
}

#[test]
fn blockpalette_refresh_lists_and_places_block() {
    let mut app = fresh();
    let doc = foreign_doc(&app);
    let name = app
        .import_document_as_block(doc, "Fixture".to_string())
        .unwrap();
    app.refresh_block_palette();
    assert!(app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "Fixture"));
    app.start_block_placement(&name);
    let cmd = app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .expect("INSERT running");
    assert_eq!(cmd.name(), "-INSERT");
    assert_eq!(app.block_dialogs.block_palette.placing.as_deref(), Some("Fixture"));
}

#[test]
fn blockpalette_reflects_new_block_without_reopen() {
    use document::types::Transform;

    let mut app = fresh();
    let i = app.active_tab;

    // Reproduce the user-facing flow: select entities and run the BLOCK
    // command, which goes through `create_block_from_entities` (not the
    // clipboard / paste-as-block path).
    let mut line = Line::new();
    line.start = Vector3::ZERO;
    line.end = Vector3::new(10.0, 0.0, 0.0);
    let first = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i].scene.select_entity(first, false);
    app.panels_shown.show_block_palette = true;
    let ws = Transform::identity();
    let id = Transform::identity();
    app.tabs[i]
        .scene
        .create_block_from_entities(&[first], "First", &ws, &id)
        .unwrap();
    app.refresh_block_palette_if_stale();
    assert!(app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "First"));

    // Create a second block on the same tab, then re-run the per-update
    // stale check. It must pick up the new block WITHOUT reopening.
    line = Line::new();
    line.start = Vector3::ZERO;
    line.end = Vector3::new(9.0, 0.0, 0.0);
    let second = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i].scene.select_entity(second, false);
    app.tabs[i]
        .scene
        .create_block_from_entities(&[second], "Second", &ws, &id)
        .unwrap();
    app.refresh_block_palette_if_stale();
    assert!(
        app.block_dialogs.block_palette.blocks.iter().any(|b| b.name == "Second"),
        "Second must appear without reopening the panel"
    );
}

#[test]
fn block_name_from_file_avoids_collisions() {
    let mut app = fresh();
    let i = app.active_tab;
    let mut line = Line::new();
    line.start = Vector3::ZERO;
    line.end = Vector3::new(1.0, 0.0, 0.0);
    app.tabs[i]
        .scene
        .define_block_from_owned_entities(
            vec![EntityType::Line(line)],
            "Chair",
            glam::DVec3::ZERO,
        )
        .unwrap();
    assert_eq!(app.block_name_from_file("Chair"), "Chair (2)");
    assert_eq!(app.block_name_from_file("Table"), "Table");
}

#[test]
fn save_as_rebases_live_doc_paths() {
    // F4: on Save-As completion the live document's relative reference
    // paths are rebased onto the new base dir (same helper the save
    // snapshot used), so the session agrees with the file just written.
    let mut app = fresh();
    let i = app.active_tab;
    let dir = std::env::temp_dir().join(format!(
        "ocs_saveas_rebase_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let old_dir = dir.join("old");
    let new_dir = dir.join("new");
    std::fs::create_dir_all(&old_dir).unwrap();
    std::fs::create_dir_all(&new_dir).unwrap();
    let mut br = document::tables::BlockRecord::new("PLAN");
    br.flags.is_xref = true;
    br.xref_path = "refs/plan.dwg".to_string();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    app.tabs[i].current_path = Some(old_dir.join("host.dwg"));
    let tab_id = app.tabs[i].id;
    let job_id = 4242u64;
    app.file_jobs.active_save_jobs.insert(tab_id, job_id);
    let outcome = crate::app::SaveOutcome {
        job_id,
        tab_id,
        epoch: app.tabs[i].scene.epochs.geometry_epoch,
        revision: app.tabs[i].edit_revision,
        camera_generation: app.tabs[i].scene.epochs.camera_generation,
        path: new_dir.join("host.dwg"),
        physical_path: None,
        version: app.tabs[i].scene.session.document.version,
        previous_autosave: None,
        set_current_path: true,
        purpose: crate::app::SavePurpose::SaveAs,
        continuation: crate::app::SaveContinuation::None,
        refreshed_preview: None,
        own_folders: Default::default(),
        gradings_as_blocks: 0,
        result: Ok(()),
    };
    let _ = app.on_save_finished(outcome);
    assert_eq!(
        app.tabs[i].current_path.as_deref(),
        Some(new_dir.join("host.dwg").as_path())
    );
    let br = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN")
        .unwrap();
    assert_eq!(br.xref_path, "../old/refs/plan.dwg");
    std::fs::remove_dir_all(&dir).ok();
}

fn palette_tmpdir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ocs_palette_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn palette_output(app: &OpenCADStudio, start: usize) -> String {
    app.command_line.history[start..]
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn draworder_from_xref_row_moves_both_placements_and_undo_restores_them() {
    use crate::app::Message;
    use crate::ui::window::xref_manager::XrefRowId;
    use document::{entities::Insert, tables::BlockRecord};

    let mut app = fresh();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let mut ortho = BlockRecord::new("ORTHO");
    ortho.flags.is_xref = true;
    ortho.xref_path = "maps/ortho.dwg".into();
    ortho.handle = scene.session.document.allocate_handle();
    scene.session.document.block_records.add(ortho).unwrap();
    let placement = || EntityType::Insert(Box::new(Insert::new("ORTHO", Vector3::ZERO)));
    let first = scene.add_entity_clone(placement());
    let line = scene.add_entity_clone(EntityType::Line(Line::new()));
    let second = scene.add_entity_clone(placement());
    let mut locked = document::tables::Layer::new("Locked");
    locked.handle = scene.session.document.allocate_handle();
    locked.flags.locked = true;
    let mut insert = placement();
    insert.common_mut().layer = "Locked".into();
    insert.common_mut().layer_handle = Some(locked.handle);
    scene.session.document.layers.add(locked).unwrap();
    let fixed = scene.add_entity_clone(insert);
    app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_draworder_host.dwg"));
    app.refresh_xref_manager();
    let entry = app
        .xref_ui
        .xref_manager
        .entries
        .iter()
        .find(|e| e.name == "ORTHO")
        .unwrap();
    let id = XrefRowId::of(entry.key, &entry.saved_path);
    let order = |app: &OpenCADStudio| {
        let depths = app.tabs[i].scene.draw_depth_map();
        let mut placed = [first, line, second, fixed];
        placed.sort_by(|a, b| depths[&a.value()][0].total_cmp(&depths[&b.value()][0]));
        placed
    };
    assert_eq!(order(&app), [first, line, second, fixed]);
    let stale = XrefRowId::of(0, "missing.dwg");
    let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(stale, false)));
    assert_eq!(order(&app), [first, line, second, fixed]);
    let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id.clone(), false)));
    assert_eq!(order(&app), [first, second, line, fixed]);
    let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id.clone(), true)));
    assert_eq!(order(&app), [line, fixed, first, second]);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(order(&app), [first, second, line, fixed]);

    // A paper-space command must not reach the model's placements.
    let scene = &mut app.tabs[i].scene;
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    app.refresh_xref_manager();
    let before = app.tabs[i].history.undo_stack.len();
    let _ = app.update(Message::Xref(XrefMsg::RowDrawOrder(id, true)));
    assert_eq!(app.tabs[i].history.undo_stack.len(), before);
}

#[test]
fn xref_rowop_unknown_id_is_noop() {
    // #49 RED: row messages carry (key, saved_path) identity and resolve
    // at dispatch; a deleted row's id must no-op instead of hitting whatever
    // row now sits at the old index. Fails to compile until the payload
    // carries XrefRowId instead of usize.
    use crate::app::Message;
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    let mut app = fresh();
    let i = app.active_tab;
    let start = app.command_line.history.len();
    let ghost = XrefRowId {
        key: u64::MAX,
        saved_path: "gone.dwg".to_string(),
    };
    let records_before = app.tabs[i].scene.session.document.block_records.iter().count();
    let _ = app.update(Message::Xref(XrefMsg::RowOp(ghost, XrefPaletteOp::Detach)));
    assert_eq!(
        app.tabs[i].scene.session.document.block_records.iter().count(),
        records_before,
        "no-op must not disturb the document"
    );
    let out = palette_output(&app, start);
    assert!(
        !out.contains("detached"),
        "unknown id must not detach anything, got: {out:?}"
    );
}

#[test]
fn palette_rowop_nested_reports_per_entry() {
    // Behavioral matrix: every row op on a NESTED row via the GUI
    // message path. Nested rows must report per-entry errors (CLI
    // wording), never silently skip.
    use crate::app::Message;
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    use document::tables::BlockRecord;
    let dir = palette_tmpdir("nestedmatrix");
    let mut host_doc = document::Document::new();
    let mut inner = BlockRecord::new("INNER");
    inner.flags.is_xref = true;
    inner.xref_path = "inner.dwg".to_string();
    host_doc.block_records.add(inner).unwrap();
    let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
    std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
    let mut app = fresh();
    let i = app.active_tab;
    let mut br = BlockRecord::new("HOST");
    br.flags.is_xref = true;
    br.xref_path = dir.join("host.dwg").to_string_lossy().into_owned();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    app.refresh_xref_manager();
    let row = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .find(|e| e.name == "INNER")
        .expect("nested INNER listed");
    assert!(row.parent_key.is_some());
    let row_id = XrefRowId::of(row.key, &row.saved_path);
    for op in [
        XrefPaletteOp::Detach,
        XrefPaletteOp::Unload,
        XrefPaletteOp::Reload,
        XrefPaletteOp::Bind,
        XrefPaletteOp::Overlay,
    ] {
        let start = app.command_line.history.len();
        let _ = app.update(Message::Xref(XrefMsg::RowOp(row_id.clone(), op)));
        let out = palette_output(&app, start);
        assert!(
            out.contains("INNER"),
            "op {op:?} on nested row gave: {out:?}"
        );
        assert!(
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("HOST")
                .is_some(),
            "op {op:?} must not mutate the direct reference"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_palette_rename_handles_cancel_commit_filter_and_undo() {
    use crate::ui::window::xref_manager::XrefRowId;
    let mut app = fresh();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let mut record = document::tables::BlockRecord::new("PLAN");
    record.handle = doc.allocate_handle();
    record.xref_path = "maps/plan.dwg".into();
    record.flags.is_xref = true;
    let id = XrefRowId::of(record.handle.value(), &record.xref_path);
    doc.block_records.add(record).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new("PLAN", Vector3::ZERO))))
        .unwrap();
    app.refresh_xref_manager();
    let send = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::Xref(msg));
    };
    let name = |app: &OpenCADStudio| {
        let name = &app.xref_ui.xref_manager.entries[0].name;
        let doc = &app.tabs[i].scene.session.document;
        assert!(matches!(doc.get_entity(insert), Some(EntityType::Insert(ins)) if &ins.block_name == name));
        assert_eq!(doc.block_records.get(name).unwrap().handle.value(), id.key);
        name.clone()
    };
    send(&mut app, XrefMsg::RenameStart(id.clone()));
    send(&mut app, XrefMsg::RenameInput("discard".into()));
    send(&mut app, XrefMsg::RenameCancel);
    assert!(app.xref_ui.xref_manager.rename.is_none());
    assert_eq!(name(&app), "PLAN");
    send(&mut app, XrefMsg::RenameStart(id.clone()));
    send(&mut app, XrefMsg::RenameInput("bad|name".into()));
    send(&mut app, XrefMsg::RenameApply(id.clone()));
    assert!(app.xref_ui.xref_manager.rename.is_some());
    assert_eq!(name(&app), "PLAN");
    send(&mut app, XrefMsg::RenameInput("Mapa Łodzi".into()));
    send(&mut app, XrefMsg::RenameApply(id.clone()));
    assert_eq!(name(&app), "Mapa Łodzi");
    assert_eq!(app.tabs[i].xref_report[0].0, "Mapa Łodzi");
    assert_eq!(app.xref_ui.xref_manager.entries[0].saved_path, id.saved_path);
    send(&mut app, XrefMsg::FilterChanged("łodzi".into()));
    assert_eq!(app.xref_ui.xref_manager.display_rows().len(), 2);
    send(&mut app, XrefMsg::FilterChanged(String::new()));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.tabs[i].xref_report[0].0, "PLAN");
    app.refresh_xref_manager();
    assert_eq!(name(&app), "PLAN");
    let _ = app.update(Message::History(HistoryMsg::Redo));
    assert_eq!(app.tabs[i].xref_report[0].0, "Mapa Łodzi");
    app.refresh_xref_manager();
    assert_eq!(name(&app), "Mapa Łodzi");
}

#[test]
fn palette_detach_unload_rowop_gui_path() {
    // Reproduction for "Detach/Unload from the palette do nothing":
    // drive the exact GUI message path (row right-click menu item).
    use crate::app::Message;
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    use document::tables::BlockRecord;
    let mut app = fresh();
    let i = app.active_tab;
    for name in ["PLAN", "SITE"] {
        let mut br = BlockRecord::new(name);
        br.flags.is_xref = true;
        br.xref_path = format!("old/{}.dwg", name.to_lowercase());
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    }
    app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_repro_host.dwg"));
    app.refresh_xref_manager();
    let plan = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .find(|e| e.name == "PLAN")
        .expect("PLAN listed")
        .clone();
    let plan_id = XrefRowId::of(plan.key, &plan.saved_path);
    let start = app.command_line.history.len();
    let _ = app.update(Message::Xref(XrefMsg::RowOp(plan_id, XrefPaletteOp::Detach)));
    let out = palette_output(&app, start);
    assert!(out.contains("PLAN"), "detach output missing, got: {out:?}");
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .is_none(),
        "PLAN definition must be gone"
    );
    let site = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .find(|e| e.name == "SITE")
        .expect("SITE listed")
        .clone();
    let site_id = XrefRowId::of(site.key, &site.saved_path);
    let start = app.command_line.history.len();
    let _ = app.update(Message::Xref(XrefMsg::RowOp(site_id, XrefPaletteOp::Unload)));
    let out = palette_output(&app, start);
    assert!(out.contains("SITE"), "unload output missing, got: {out:?}");
    assert_eq!(
        app.xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "SITE")
            .unwrap()
            .status,
        crate::io::xref_model::RefStatus::Unloaded
    );
}

/// Removing a reference without the right-click menu: after a click in
/// the list, Delete detaches the selected references (one undo step) and
/// leaves the drawing's own selection alone; a click in the drawing gives
/// Delete back to the drawing. The toolbar's Detach is greyed until a
/// reference is selected.
#[test]
fn delete_in_the_reference_list_detaches_the_selected_references() {
    use crate::app::Message;
    use crate::ui::window::xref_manager::XrefRowId;
    use document::tables::BlockRecord;
    let mut app = fresh();
    let i = app.active_tab;
    for name in ["PLAN", "SITE"] {
        let mut br = BlockRecord::new(name);
        br.flags.is_xref = true;
        br.xref_path = format!("old/{}.dwg", name.to_lowercase());
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    }
    app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_repro_host.dwg"));
    app.panels_shown.show_external_references = true;
    app.refresh_xref_manager();
    let row = |app: &OpenCADStudio, name: &str| {
        let e = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name} listed"));
        XrefRowId::of(e.key, &e.saved_path)
    };
    let has = |app: &OpenCADStudio, name: &str| {
        app.tabs[i].scene.session.document.block_records.get(name).is_some()
    };
    assert!(app.xref_ui.xref_manager.detach_gate().is_some(), "nothing selected");

    // Delete without a click in the list stays the drawing's.
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
    assert!(has(&app, "PLAN") && has(&app, "SITE"));

    let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "PLAN"))));
    assert!(app.xref_ui.xref_manager.keys_active);
    assert!(app.xref_ui.xref_manager.detach_gate().is_none());
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
    assert!(!has(&app, "PLAN"), "Delete detached PLAN");
    assert!(has(&app, "SITE"), "SITE was not selected");

    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(has(&app, "PLAN"), "one undo step brings it back");

    // A click in the drawing gives Delete back to the drawing.
    let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "SITE"))));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    assert!(!app.xref_ui.xref_manager.keys_active);
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("DELETE".into())));
    assert!(has(&app, "SITE"));

    // Esc in the list gives the keys back as well.
    let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row(&app, "SITE"))));
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(!app.xref_ui.xref_manager.keys_active);
}

#[test]
fn palette_overlay_and_pathtype_rowop_gui_path() {
    // Row-menu Overlay + Change-Path row ops on a direct row via the
    // GUI message path: type flag flips, saved path clears.
    use crate::app::Message;
    use crate::io::xref_model::{Pathtype, RefType};
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    use document::tables::BlockRecord;
    let mut app = fresh();
    let i = app.active_tab;
    let mut br = BlockRecord::new("PLAN");
    br.flags.is_xref = true;
    br.xref_path = "old/plan.dwg".to_string();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    app.tabs[i].current_path = Some(std::env::temp_dir().join("ocs_rowop_host.dwg"));
    app.refresh_xref_manager();
    let plan = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .find(|e| e.name == "PLAN")
        .expect("PLAN listed")
        .clone();
    let plan_id = XrefRowId::of(plan.key, &plan.saved_path);
    let start = app.command_line.history.len();
    let _ = app.update(Message::Xref(XrefMsg::RowOp(plan_id.clone(), XrefPaletteOp::Overlay)));
    let out = palette_output(&app, start);
    assert!(out.contains("PLAN"), "got: {out:?}");
    let br = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN")
        .unwrap();
    assert!(br.flags.is_xref_overlay && !br.flags.is_xref);
    assert_eq!(
        app.xref_ui.xref_manager
            .entries
            .iter()
            .find(|e| e.name == "PLAN")
            .unwrap()
            .ref_type,
        RefType::Overlay
    );
    let _ = app.update(Message::Xref(XrefMsg::ToggleRowType(plan_id.clone())));
    let current = &app.tabs[i]
        .scene
        .session
        .document
        .block_records
        .get("PLAN")
        .unwrap()
        .flags;
    assert!(current.is_xref && !current.is_xref_overlay);
    let _ = app.update(Message::Xref(XrefMsg::ToggleRowType(plan_id.clone())));
    assert!(
        app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("PLAN")
            .unwrap()
            .flags
            .is_xref_overlay
    );
    let start = app.command_line.history.len();
    let _ = app.update(Message::Xref(XrefMsg::RowOp(
        plan_id,
        XrefPaletteOp::Pathtype(Pathtype::None),
    )));
    let out = palette_output(&app, start);
    assert!(out.contains("PLAN"), "got: {out:?}");
    let br = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN")
        .unwrap();
    assert_eq!(
        br.xref_path, "plan.dwg",
        "Remove Path strips to the bare filename"
    );
}

#[test]
fn palette_reload_all_resolves_direct_refs() {
    // Toolbar Reload All against a real on-disk reference: full
    // resolve, per-ref report, entry back to Loaded.
    use document::tables::BlockRecord;
    let dir = palette_tmpdir("reloadall");
    let ref_doc = document::Document::new();
    let bytes = crate::io::save_to_bytes(&ref_doc, "dwg", ref_doc.version).unwrap();
    std::fs::write(dir.join("plan.dwg"), &bytes).unwrap();
    let mut app = fresh();
    let i = app.active_tab;
    let mut br = BlockRecord::new("PLAN");
    br.flags.is_xref = true;
    br.xref_path = dir.join("plan.dwg").to_string_lossy().into_owned();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    app.tabs[i].current_path = Some(dir.join("host.dwg"));
    let start = app.command_line.history.len();
    app.xref_manager_reload_all();
    let out = palette_output(&app, start);
    assert!(
        out.contains("PLAN"),
        "reload-all must report the reference, got: {out:?}"
    );
    let entry = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .find(|e| e.name == "PLAN")
        .expect("PLAN listed");
    assert_eq!(
        entry.status,
        crate::io::xref_model::RefStatus::Loaded,
        "PLAN must resolve Loaded"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A PDF underlay whose file changed is read again by Reload on its row,
/// by Reload All and by the commands, and is no longer stale (#6405).
#[test]
fn a_changed_underlay_file_is_read_again() {
    use crate::io::xref_model::RefStatus;
    use crate::scene::model::pdf_raster;
    use crate::ui::window::xref_manager::XrefPaletteOp;
    use document::objects::{ObjectType, UnderlayDefinition};
    let page = |width: u32| {
        let mut bytes = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (n, object) in [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} 72] >>"),
        ]
        .iter()
        .enumerate()
        {
            offsets.push(bytes.len());
            bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).as_bytes());
        }
        let xref = bytes.len();
        bytes.extend(b"xref\n0 4\n0000000000 65535 f \n");
        for offset in offsets {
            bytes.extend(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend(format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
        bytes
    };
    let dir = palette_tmpdir("pdfreload");
    let file = dir.join("sheet.pdf");
    let written = |width: u32, age: u64| {
        std::fs::write(&file, page(width)).unwrap();
        let when = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(when).unwrap();
    };
    for relative in [false, true] {
        written(72, 900);
        let stored = if relative { "sheet.pdf".to_string() } else { file.to_string_lossy().into_owned() };
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].current_path = Some(dir.join("host.dwg"));
        let document = &mut app.tabs[i].scene.session.document;
        let key = document.allocate_handle();
        let mut definition = UnderlayDefinition::pdf(&stored, "1");
        definition.handle = key;
        document.objects.insert(key, ObjectType::UnderlayDefinition(definition));
        let mut underlay = document::entities::Underlay::pdf();
        underlay.definition_handle = key;
        document.add_entity(EntityType::Underlay(Box::new(underlay))).unwrap();
        // The attach window keeps the bytes it read.
        pdf_raster::register_source(&stored, std::sync::Arc::new(page(72)));
        app.refresh_xref_manager();
        let width = || (pdf_raster::page_size_inches(&stored, "1").unwrap().0 * 72.0).round() as u32;
        let status = |app: &mut OpenCADStudio| {
            app.refresh_xref_manager();
            app.xref_ui.xref_manager.entries.iter().find(|e| e.key == key.value()).unwrap().status
        };
        for (step, way) in ["row", "all", "XRELOAD", "XREF Reload sheet*"].into_iter().enumerate() {
            let new = 144 + 72 * step as u32;
            written(new, 600 - 100 * step as u64);
            assert_eq!(status(&mut app), RefStatus::Stale, "{way} {relative}");
            match way {
                "row" => {
                    let row = app.xref_ui.xref_manager.entries.iter().position(|e| e.key == key.value()).unwrap();
                    app.xref_ui.xref_manager.selected.insert(row);
                    app.xref_manager_op(XrefPaletteOp::Reload);
                }
                "all" => drop(app.update(crate::app::Message::Xref(XrefMsg::ManagerReloadAll))),
                command => drop(app.run_command_line(command)),
            }
            assert_eq!(width(), new, "{way} {relative}");
            assert_eq!(status(&mut app), RefStatus::Loaded, "{way} {relative}");
        }
        // A file that is gone keeps what was read.
        std::fs::remove_file(&file).unwrap();
        let kept = pdf_raster::registered_source_bytes(&stored).is_some();
        let _ = app.run_command_line("XRELOAD");
        assert_eq!(pdf_raster::registered_source_bytes(&stored).is_some(), kept);
        assert_eq!(status(&mut app), RefStatus::NotFound);
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn find_replace_prompt_prefills_command_line() {
    // Toolbar Find and Replace hands the existing `XREF Path Find`
    // parsing a prefilled command line.
    use crate::app::Message;
    let mut app = fresh();
    let _ = app.update(Message::Xref(XrefMsg::FindReplacePrompt));
    assert_eq!(app.command_line.input, "XREF Path Find ");
}

#[test]
fn palette_unload_nested_reports_per_entry() {
    // F6: palette Unload on a nested row reports the per-entry nested
    // error (CLI wording) instead of the confusing 'no loaded reference'.
    use crate::ui::window::xref_manager::XrefPaletteOp;
    use document::tables::BlockRecord;
    let dir = palette_tmpdir("nested");
    let mut host_doc = document::Document::new();
    let mut inner = BlockRecord::new("INNER");
    inner.flags.is_xref = true;
    inner.xref_path = "inner.dwg".to_string();
    host_doc.block_records.add(inner).unwrap();
    let bytes = crate::io::save_to_bytes(&host_doc, "dwg", host_doc.version).unwrap();
    std::fs::write(dir.join("host.dwg"), &bytes).unwrap();
    let mut app = fresh();
    let i = app.active_tab;
    let mut br = BlockRecord::new("HOST");
    br.flags.is_xref = true;
    br.xref_path = dir.join("host.dwg").to_string_lossy().into_owned();
    br.handle = app.tabs[i].scene.session.document.allocate_handle();
    app.tabs[i].scene.session.document.block_records.add(br).unwrap();
    app.tabs[i].current_path = Some(dir.join("app.dwg"));
    app.refresh_xref_manager();
    let idx = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .position(|e| e.name == "INNER")
        .expect("nested INNER listed");
    assert!(app.xref_ui.xref_manager.entries[idx].parent_key.is_some());
    app.xref_ui.xref_manager.selected.insert(idx);
    let start = app.command_line.history.len();
    app.xref_manager_op(XrefPaletteOp::Unload);
    let out = palette_output(&app, start);
    assert!(out.contains("INNER"), "got: {out:?}");
    assert_eq!(app.command_line.history.len(), start + 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn palette_reload_loads_unloaded_image() {
    // Palette Reload on an unloaded image row loads it again (#3368).
    use crate::io::xref_model::RefKind;
    use crate::ui::window::xref_manager::XrefPaletteOp;
    use document::objects::{ImageDefinition, ObjectType};
    let dir = palette_tmpdir("imgreload");
    let mut app = fresh();
    let i = app.active_tab;
    let h = app.tabs[i].scene.session.document.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("img.png", 8, 8);
    def.handle = h;
    app.tabs[i]
        .scene
        .session.document
        .objects
        .insert(h, ObjectType::ImageDefinition(def));
    let mut img = document::entities::RasterImage::new(
        "img.png",
        document::types::Vector3::ZERO,
        8.0,
        8.0,
    );
    img.definition_handle = Some(h);
    app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::RasterImage(Box::new(img)))
        .unwrap();
    app.tabs[i].current_path = Some(dir.join("host.dwg"));
    app.refresh_xref_manager();
    let idx = app
        .xref_ui.xref_manager
        .entries
        .iter()
        .position(|e| e.kind == RefKind::Image)
        .expect("image listed");
    let key = app.xref_ui.xref_manager.entries[idx].key;
    app.xref_ui.xref_manager.selected.insert(idx);
    app.tabs[i].xref_unloaded.add(key);
    let start = app.command_line.history.len();
    app.xref_manager_op(XrefPaletteOp::Reload);
    let out = palette_output(&app, start);
    assert!(!out.contains("drawing references only"), "got: {out:?}");
    assert!(
        !app.tabs[i].xref_unloaded.is_unloaded(key),
        "image must be loaded again"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn interactive_dialog_action_pick_updates_table() {
    use crate::command::{CadCommand, CmdResult};
    use ocs_plugin_api::dialog::{
        DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
    };
    use std::collections::HashMap;

    struct MockStartupCommand {
        scripts: Vec<String>,
    }

    impl CadCommand for MockStartupCommand {
        fn name(&self) -> &'static str {
            "MOCKSTARTUP"
        }
        fn prompt(&self) -> String {
            "Mock startup prompt".to_string()
        }
        fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
            CmdResult::Cancel
        }
        fn on_enter(&mut self) -> CmdResult {
            CmdResult::Cancel
        }

        fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
            Some(self)
        }

        fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
            Some(self)
        }
    }

    impl crate::command::DialogCommand for MockStartupCommand {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            if event.control_id == "file_input" && event.action == "pick" {
                if let Some(DialogValue::FilePath(p)) = event.value {
                    self.scripts.push(p);
                    let mut updates = HashMap::new();
                    updates.insert(
                        "scripts_table".to_string(),
                        DialogValue::Table(
                            self.scripts.iter().map(|s| vec![s.clone()]).collect(),
                        ),
                    );
                    updates.insert(
                        "file_input".to_string(),
                        DialogValue::FilePath(String::new()),
                    );
                    return DialogActionResponse::UpdateValues(updates);
                }
            }
            DialogActionResponse::None
        }
    }

    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].active_cmd = Some(Box::new(MockStartupCommand {
        scripts: Vec::new(),
    }));

    let def = DialogDef::new("Startup Test")
        .with_control(DialogControl::FilePicker {
            id: "file_input".to_string(),
            label: "Select Script:".to_string(),
            default_path: String::new(),
            filter_name: "LISP".to_string(),
            extensions: vec!["lsp".to_string()],
            save: false,
        })
        .with_control(DialogControl::Table {
            id: "scripts_table".to_string(),
            label: Some("Startup Scripts".to_string()),
            headers: vec!["Path".to_string()],
            rows: vec![],
            allow_add: true,
            allow_delete: true,
        });

    app.open_plugin_dialog(def);

    let initial_table = app
        .plugins.plugin_dialog_state
        .as_ref()
        .unwrap()
        .table_values
        .get("scripts_table")
        .unwrap();
    assert_eq!(initial_table.len(), 0);

    // Simulate typing into the file input (should send "change", not "pick")
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::FileTextChange(
        "file_input".to_string(),
        "C:/AutoLISP/partial".to_string(),
    )));
    {
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.table_values.get("scripts_table").unwrap().len(), 0);
        assert_eq!(
            state.file_values.get("file_input").unwrap(),
            "C:/AutoLISP/partial"
        );
    }

    // Simulate picking a file via Browse dialog (sends "pick")
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::FilePicked(
        "file_input".to_string(),
        Some(std::path::PathBuf::from("C:/AutoLISP/my_startup.lsp")),
    )));

    let updated_state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    let updated_table = updated_state.table_values.get("scripts_table").unwrap();
    assert_eq!(updated_table.len(), 1);
    assert_eq!(updated_table[0][0], "C:/AutoLISP/my_startup.lsp");
    assert_eq!(updated_state.file_values.get("file_input").unwrap(), "");
}

#[test]
fn interactive_dialog_choice_static_and_dynamic_text_and_tab_routing() {
    use crate::command::{CadCommand, CmdResult};
    use ocs_plugin_api::dialog::{
        DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    let recorded_events: Arc<Mutex<Vec<DialogEvent>>> = Arc::new(Mutex::new(Vec::new()));

    struct ChoiceRecorderCmd {
        events: Arc<Mutex<Vec<DialogEvent>>>,
        pending_updates: Vec<(String, HashMap<String, DialogValue>)>,
    }

    impl CadCommand for ChoiceRecorderCmd {
        fn name(&self) -> &'static str {
            "CHOICERECORDER"
        }
        fn prompt(&self) -> String {
            "Choice recorder".to_string()
        }
        fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
            CmdResult::Cancel
        }
        fn on_enter(&mut self) -> CmdResult {
            CmdResult::Cancel
        }

        fn plugin_command(&self) -> Option<&dyn crate::command::PluginCommand> {
            Some(self)
        }

        fn plugin_command_mut(&mut self) -> Option<&mut dyn crate::command::PluginCommand> {
            Some(self)
        }

        fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
            Some(self)
        }

        fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
            Some(self)
        }
    }

    impl crate::command::DialogCommand for ChoiceRecorderCmd {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            self.events.lock().unwrap().push(event.clone());
            if event.control_id == "mode" && event.action == "change" {
                let mut updates = HashMap::new();
                updates.insert(
                    "submode".to_string(),
                    DialogValue::ChoiceOptions {
                        options: vec!["Dyn X".to_string(), "Dyn Y".to_string()],
                        selected_index: 1,
                    },
                );
                self.pending_updates
                    .push(("Choice Test".to_string(), updates));
            }
            DialogActionResponse::None
        }
    }

    impl crate::command::PluginCommand for ChoiceRecorderCmd {
        fn take_pending_panel_updates(
            &mut self,
        ) -> Vec<(String, HashMap<String, DialogValue>)> {
            std::mem::take(&mut self.pending_updates)
        }
    }

    let mut app = fresh();
    let _ = app.update(Message::Tab(TabMsg::New));
    let second_tab = app.active_tab;
    let opening_tab = 0;
    assert_ne!(opening_tab, second_tab);
    app.active_tab = opening_tab;
    app.tabs[opening_tab].active_cmd = Some(Box::new(ChoiceRecorderCmd {
        events: recorded_events.clone(),
        pending_updates: Vec::new(),
    }));

    let def = DialogDef::new("Choice Test")
        .with_control(DialogControl::Choice {
            id: "mode".to_string(),
            label: "Mode".to_string(),
            options: vec!["Static Alpha".to_string(), "Static Beta".to_string()],
            default_index: 0,
        })
        .with_control(DialogControl::Choice {
            id: "submode".to_string(),
            label: "Submode".to_string(),
            options: vec!["Init 1".to_string()],
            default_index: 0,
        });

    app.open_plugin_dialog_on_tab(opening_tab, def, None);

    // Switch active_tab to the other tab to verify events still route to opening_tab
    app.active_tab = second_tab;
    assert_ne!(app.active_tab, opening_tab);

    // Select static option index 1 ("Static Beta")
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ChoiceSelect("mode".to_string(), 1)));

    {
        let events = recorded_events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].control_id, "mode");
        assert_eq!(events[0].action, "change");
        assert_eq!(
            events[0].value,
            Some(DialogValue::Choice {
                index: 1,
                text: "Static Beta".to_string(),
            })
        );
    }

    // Verify pending panel updates updated the open dialog's "submode" options
    {
        let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
        assert_eq!(state.choice_option_text("submode", 1), "Dyn Y");
        assert_eq!(state.choice_values.get("submode").copied(), Some(1));
    }

    // Select dynamic option index 0 ("Dyn X")
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ChoiceSelect("submode".to_string(), 0)));
    {
        let events = recorded_events.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[1].value,
            Some(DialogValue::Choice {
                index: 0,
                text: "Dyn X".to_string(),
            })
        );
    }
}

#[test]
fn interactive_dialog_button_fallback_when_command_returns_none() {
    use ocs_plugin_api::dialog::{DialogControl, DialogDef};

    let mut app = fresh();
    let def = DialogDef::new("Button Fallback Test")
        .with_control(DialogControl::Text {
            id: "txt".to_string(),
            label: "Text".to_string(),
            default: "initial".to_string(),
        })
        .with_control(DialogControl::Table {
            id: "tbl".to_string(),
            label: None,
            headers: vec!["Col".to_string()],
            rows: vec![vec!["Row1".to_string()]],
            allow_add: true,
            allow_delete: true,
        })
        .with_control(DialogControl::Button {
            id: "btn_clear".to_string(),
            label: "Clear".to_string(),
            action: Some("clear".to_string()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Button {
            id: "btn_reset".to_string(),
            label: "Reset".to_string(),
            action: Some("reset".to_string()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Button {
            id: "btn_close".to_string(),
            label: "Close".to_string(),
            action: Some("close".to_string()),
            align_h: None,
            width: None,
        });

    app.open_plugin_dialog(def);

    // Mutate text value, then test "clear" button fallback
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
        "txt".to_string(),
        "modified".to_string(),
    )));
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_clear".to_string(),
        Some("clear".to_string()),
    )));
    assert!(app
        .plugins.plugin_dialog_state
        .as_ref()
        .unwrap()
        .table_values
        .get("tbl")
        .unwrap()
        .is_empty());
    assert_eq!(
        app.plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .text_values
            .get("txt")
            .unwrap(),
        "modified"
    );

    // Test "reset" button fallback restores initial defaults
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_reset".to_string(),
        Some("reset".to_string()),
    )));
    assert_eq!(
        app.plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .text_values
            .get("txt")
            .unwrap(),
        "initial"
    );
    assert_eq!(
        app.plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .table_values
            .get("tbl")
            .unwrap()
            .len(),
        1
    );

    // Test "close" button fallback closes the dialog
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_close".to_string(),
        Some("close".to_string()),
    )));
    assert!(app.plugins.plugin_dialog_state.is_none());
}

#[test]
fn interactive_dialog_autolisp_exact_flow() {
    use crate::command::CadCommand;
    use ocs_plugin_api::dialog::*;

    let mut app = fresh();
    let opening_tab = app.active_tab;

    // Command simulating interactive AutoLISP callback
    struct MockLispCommand {
        received_events: Vec<DialogEvent>,
    }
    impl CadCommand for MockLispCommand {
        fn name(&self) -> &'static str {
            "TESTDIALOG"
        }
        fn prompt(&self) -> String {
            String::new()
        }
        fn on_point(&mut self, _pt: glam::DVec3) -> crate::command::CmdResult {
            crate::command::CmdResult::Done
        }
        fn on_enter(&mut self) -> crate::command::CmdResult {
            crate::command::CmdResult::Done
        }

        fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
            Some(self)
        }

        fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
            Some(self)
        }
    }

    impl crate::command::DialogCommand for MockLispCommand {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            self.received_events.push(event.clone());
            let mut updates = std::collections::HashMap::new();

            if event.action == "pick" {
                // Like interactive_dialog_test.lsp:
                // (setq picked (oca-get "picker" values))
                // (setq current-tbl (oca-get "tbl_files" values))
                let picked = event
                    .current_values
                    .get("picker")
                    .and_then(|v| match v {
                        DialogValue::FilePath(p) => Some(p.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let mut tbl = event
                    .current_values
                    .get("tbl_files")
                    .and_then(|v| match v {
                        DialogValue::Table(rows) => Some(rows.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();

                if !picked.is_empty() {
                    tbl.push(vec![picked, "Active".to_string()]);
                    updates.insert("tbl_files".to_string(), DialogValue::Table(tbl.clone()));
                    updates.insert("picker".to_string(), DialogValue::FilePath(String::new()));
                    updates.insert(
                        "lbl_status".to_string(),
                        DialogValue::Text(format!("Added file. Total in list: {}", tbl.len())),
                    );
                    return DialogActionResponse::UpdateValues(updates);
                }
            } else if event.control_id == "btn_clear" {
                // Empty list clears table:
                updates.insert("tbl_files".to_string(), DialogValue::Table(Vec::new()));
                updates.insert(
                    "lbl_status".to_string(),
                    DialogValue::Text("List cleared. 0 items in table.".to_string()),
                );
                return DialogActionResponse::UpdateValues(updates);
            } else if event.control_id == "btn_inspect" {
                let mode = event
                    .current_values
                    .get("cmb_mode")
                    .and_then(|v| match v {
                        DialogValue::Choice { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let log = event
                    .current_values
                    .get("chk_log")
                    .and_then(|v| match v {
                        DialogValue::Bool(b) => Some(*b),
                        _ => None,
                    })
                    .unwrap_or(false);
                updates.insert(
                    "lbl_status".to_string(),
                    DialogValue::Text(format!(
                        "Active Mode: \"{}\" | Console Log: {}",
                        mode,
                        if log { "ON" } else { "OFF" }
                    )),
                );
                return DialogActionResponse::UpdateValues(updates);
            }

            DialogActionResponse::None
        }
    }

    app.tabs[opening_tab].active_cmd = Some(Box::new(MockLispCommand {
        received_events: Vec::new(),
    }));

    let def = DialogDef::new("AutoLISP Reactive Dialog Test")
        .with_control(DialogControl::Label {
            id: "lbl_status".to_string(),
            text: "Ready - Pick a file or click buttons to test reactivity".to_string(),
            align_h: None,
        })
        .with_control(DialogControl::FilePicker {
            id: "picker".to_string(),
            label: "Pick LISP File".to_string(),
            default_path: String::new(),
            filter_name: "AutoLISP (*.lsp)".to_string(),
            extensions: vec!["lsp".to_string()],
            save: false,
        })
        .with_control(DialogControl::Button {
            id: "btn_clear".to_string(),
            label: "Clear List".to_string(),
            action: Some("clear_action".to_string()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Table {
            id: "tbl_files".to_string(),
            label: Some("Configured Scripts".to_string()),
            headers: vec!["File Path".to_string(), "Status".to_string()],
            rows: vec![
                vec!["C:/example/first.lsp".to_string(), "Active".to_string()],
                vec!["C:/example/second.lsp".to_string(), "Active".to_string()],
            ],
            allow_add: true,
            allow_delete: true,
        })
        .with_control(DialogControl::Choice {
            id: "cmb_mode".to_string(),
            label: "Execution Mode".to_string(),
            options: vec![
                "Standard".to_string(),
                "Fast".to_string(),
                "Debug".to_string(),
            ],
            default_index: 0,
        })
        .with_control(DialogControl::Checkbox {
            id: "chk_log".to_string(),
            label: "Log to Console".to_string(),
            default: true,
        })
        .with_control(DialogControl::Button {
            id: "btn_inspect".to_string(),
            label: "Inspect State".to_string(),
            action: Some("inspect_action".to_string()),
            align_h: None,
            width: None,
        });

    app.open_plugin_dialog_on_tab(opening_tab, def, None);

    // 1. Verify initial status text
    assert_eq!(
        app.plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .text_values
            .get("lbl_status")
            .unwrap(),
        "Ready - Pick a file or click buttons to test reactivity"
    );

    // 2. Simulate FilePicked event
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::FilePicked(
        "picker".to_string(),
        Some(std::path::PathBuf::from("C:/test/third.lsp")),
    )));

    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 3);
    assert_eq!(state.file_values.get("picker").unwrap(), "");
    assert_eq!(
        state.text_values.get("lbl_status").unwrap(),
        "Added file. Total in list: 3"
    );

    // 3. Inspect State button with custom action string
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_inspect".to_string(),
        Some("inspect_action".to_string()),
    )));
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(
        state.text_values.get("lbl_status").unwrap(),
        "Active Mode: \"Standard\" | Console Log: ON"
    );

    // 4. Clear List button with custom action string
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_clear".to_string(),
        Some("clear_action".to_string()),
    )));
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 0);
    assert_eq!(
        state.text_values.get("lbl_status").unwrap(),
        "List cleared. 0 items in table."
    );

    // 5. Inspect State button with None action (defaulting to click)
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_inspect".to_string(),
        None,
    )));
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(
        state.text_values.get("lbl_status").unwrap(),
        "Active Mode: \"Standard\" | Console Log: ON"
    );

    // 6. Clear List button with None action (defaulting to click)
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::ButtonClick(
        "btn_clear".to_string(),
        None,
    )));
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(state.table_values.get("tbl_files").unwrap().len(), 0);
    assert_eq!(
        state.text_values.get("lbl_status").unwrap(),
        "List cleared. 0 items in table."
    );
}

/// A date field (API v33): its calendar opens at the month the field
/// names, steps between months, and a picked day goes into the field in
/// the plugin's format and reaches the command as a "pick"; typing is a
/// "change" as in a text field, and the calendar then opens there.
#[test]
fn interactive_dialog_date_field_picks_a_day_from_its_calendar() {
    use crate::command::{CadCommand, CmdResult};
    use crate::ui::window::date_field::DateMsg;
    use ocs_plugin_api::dialog::{
        DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
    };
    use std::sync::{Arc, Mutex};

    struct DateCmd {
        events: Arc<Mutex<Vec<DialogEvent>>>,
    }
    impl CadCommand for DateCmd {
        fn name(&self) -> &'static str {
            "DATETEST"
        }
        fn prompt(&self) -> String {
            "Date test".to_string()
        }
        fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
            CmdResult::Cancel
        }
        fn on_enter(&mut self) -> CmdResult {
            CmdResult::Cancel
        }

        fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
            Some(self)
        }

        fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
            Some(self)
        }
    }

    impl crate::command::DialogCommand for DateCmd {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            self.events.lock().unwrap().push(event);
            DialogActionResponse::None
        }
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].active_cmd = Some(Box::new(DateCmd {
        events: events.clone(),
    }));
    app.open_plugin_dialog(DialogDef::new("Sheet").with_control(DialogControl::Date {
        id: "issued".to_string(),
        label: "Issued".to_string(),
        default: "26.11.2026".to_string(),
        format: "DD.MM.YYYY".to_string(),
    }));
    let date = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::Date("issued".to_string(), msg)));
    };
    let open = |app: &OpenCADStudio| {
        app.plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .open_calendar
            .clone()
    };

    date(&mut app, DateMsg::Toggle);
    assert_eq!(open(&app), Some(("issued".to_string(), 2026, 11)));
    date(&mut app, DateMsg::Month(2026, 12));
    assert_eq!(open(&app), Some(("issued".to_string(), 2026, 12)));
    date(&mut app, DateMsg::Pick("03.12.2026".to_string()));
    assert_eq!(open(&app), None);
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(state.text_values.get("issued").unwrap(), "03.12.2026");
    assert_eq!(
        state.collect_response_map().get("issued"),
        Some(&DialogValue::Text("03.12.2026".to_string()))
    );
    {
        let events = events.lock().unwrap();
        let last = events.last().unwrap();
        assert_eq!(
            (last.control_id.as_str(), last.action.as_str()),
            ("issued", "pick")
        );
        assert_eq!(
            last.value,
            Some(DialogValue::Text("03.12.2026".to_string()))
        );
    }

    let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
        "issued".to_string(),
        "1.2.2027".to_string(),
    )));
    assert_eq!(events.lock().unwrap().last().unwrap().action, "change");
    date(&mut app, DateMsg::Toggle);
    assert_eq!(open(&app), Some(("issued".to_string(), 2027, 2)));
    date(&mut app, DateMsg::Close);
    assert_eq!(open(&app), None);
    assert!(app.plugins.plugin_dialog_state.is_some(), "the dialog stays open");

    // Escape closes the open calendar first, the dialog only after.
    date(&mut app, DateMsg::Toggle);
    app.active_modal = Some(crate::app::ModalKind::PluginDialog);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert_eq!(open(&app), None);
    assert!(
        app.plugins.plugin_dialog_state.is_some(),
        "Esc closed the calendar only"
    );

    // The calendar closes on Escape itself and passes the key on: that
    // Escape is the calendar's too.
    date(&mut app, DateMsg::Toggle);
    date(&mut app, DateMsg::Close);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(
        app.plugins.plugin_dialog_state.is_some(),
        "the calendar's Escape left the dialog open"
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.plugins.plugin_dialog_state.is_none(), "the next Esc closes it");
}

/// A text field in a dialog reports each edit to the command as a
/// "change" with its text, as a panel's text field and a dialog's file
/// field do, so the command can follow the input: here it keeps a count
/// label in step. A Number field reports its text as typed.
#[test]
fn interactive_dialog_text_field_reports_each_edit() {
    use crate::command::{CadCommand, CmdResult};
    use ocs_plugin_api::dialog::{
        DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    struct FilterCmd {
        events: Arc<Mutex<Vec<DialogEvent>>>,
    }

    impl CadCommand for FilterCmd {
        fn name(&self) -> &'static str {
            "FILTERTEST"
        }
        fn prompt(&self) -> String {
            "Filter test".to_string()
        }
        fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
            CmdResult::Cancel
        }
        fn on_enter(&mut self) -> CmdResult {
            CmdResult::Cancel
        }

        fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
            Some(self)
        }

        fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
            Some(self)
        }
    }

    impl crate::command::DialogCommand for FilterCmd {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            self.events.lock().unwrap().push(event.clone());
            match (
                event.control_id.as_str(),
                event.action.as_str(),
                event.value,
            ) {
                ("filter", "change", Some(DialogValue::Text(t))) => {
                    let n = ["alpha", "beta", "alphabet"]
                        .iter()
                        .filter(|name| name.contains(t.as_str()))
                        .count();
                    DialogActionResponse::UpdateValues(HashMap::from([(
                        "count".to_string(),
                        DialogValue::Text(format!("{n} match")),
                    )]))
                }
                _ => DialogActionResponse::None,
            }
        }
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].active_cmd = Some(Box::new(FilterCmd {
        events: events.clone(),
    }));
    app.open_plugin_dialog(
        DialogDef::new("Filter")
            .with_control(DialogControl::Text {
                id: "filter".to_string(),
                label: "Name".to_string(),
                default: String::new(),
            })
            .with_control(DialogControl::Number {
                id: "size".to_string(),
                label: "Size".to_string(),
                default: 1.0,
                min: None,
                max: None,
                step: None,
            })
            .with_control(DialogControl::Label {
                id: "count".to_string(),
                text: "3 match".to_string(),
                align_h: None,
            }),
    );

    for typed in ["a", "al", "alp"] {
        let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
            "filter".to_string(),
            typed.to_string(),
        )));
    }
    let state = app.plugins.plugin_dialog_state.as_ref().unwrap();
    assert_eq!(state.text_values.get("filter").unwrap(), "alp");
    assert_eq!(state.text_values.get("count").unwrap(), "2 match");
    {
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 3);
        let last = events.last().unwrap();
        assert_eq!(last.action, "change");
        assert_eq!(last.value, Some(DialogValue::Text("alp".to_string())));
        assert_eq!(
            last.current_values.get("filter"),
            Some(&DialogValue::Text("alp".to_string()))
        );
    }

    let _ = app.update(Message::PluginDialog(PluginDialogMsg::TextChange(
        "size".to_string(),
        "2.".to_string(),
    )));
    let events = events.lock().unwrap();
    let last = events.last().unwrap();
    assert_eq!(last.control_id, "size");
    assert_eq!(last.value, Some(DialogValue::Text("2.".to_string())));
    assert_eq!(
        last.current_values.get("size"),
        Some(&DialogValue::Number(2.0))
    );
    assert!(app.plugins.plugin_dialog_state.is_some(), "the dialog stays open");
}

/// What the file sent to the back stays at the back of the block made of it.
#[test]
fn import_document_as_block_keeps_the_draw_order() {
    use document::objects::{ObjectType, SortEntitiesTable};
    let mut doc = document::Document::new();
    let first = doc.add_entity(EntityType::Line(Line::new())).unwrap();
    let back = doc.add_entity(EntityType::Circle(document::entities::Circle::new())).unwrap();
    let space = doc.header.model_space_block_handle;
    let root = doc.ensure_extension_dictionary(space);
    let mut order = SortEntitiesTable::for_block(space);
    order.handle = doc.allocate_handle();
    order.owner_handle = root;
    order.add_entry(back, first);
    order.add_entry(first, back);
    let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&root) else {
        panic!("no dictionary")
    };
    dictionary.entries.push((SortEntitiesTable::DICTIONARY_KEY.into(), order.handle));
    doc.objects.insert(order.handle, ObjectType::SortEntitiesTable(order));

    let mut app = fresh();
    let name = app.import_document_as_block(doc, "Ordered".to_string()).unwrap();
    let document = &app.tabs[app.active_tab].scene.session.document;
    let record = document.block_records.get(&name).unwrap().handle;
    let members = crate::scene::block_authoring::members(document, record);
    let drawn = ocs_session::copy_entities::in_drawing_order(document, &members);
    assert!(matches!(document.get_entity(drawn[0]), Some(EntityType::Circle(_))));
    assert!(!crate::scene::block_authoring::carries_data(document, record));
}
