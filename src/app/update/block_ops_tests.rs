//! Block delete / rename / purge characterisation. Tests only;
//! no production code changed.
//!
//! Paths covered:
//!   * command line — `RENAME BLOCK old new` (and the absence of a
//!     block-definition DELETE on the command line)
//!   * Blocks palette — `MenuAction::Remove` (there is no rename action)
//!   * plugin API — `HostSession::table_operation(BlockDelete / BlockRename)`
//!   * control/"MCP" — `{"protocol":1,"op":"block_delete"}`
//!   * PURGE — `PURGE BLOCKS`
//!
//! Every scenario is built in code; expected values are hand-written constants.
//! Naming follows the BEDIT convention: `locked_*` for behaviour we want to
//! keep, `documenting_*` for behaviour we expect to change.
//!
//! Every path goes through the shared block service
//! (`crate::scene::block_service`). The `documenting_*` cells whose behaviour
//! changed on purpose were converted to `locked_*` tests pinning the new,
//! shared outcome.

use crate::app::OpenCADStudio;
use document::entities::{
    Block as BlockEntity, BlockEnd, Dimension, DimensionAligned, Insert, LeaderContentType, Line,
    MultiLeader,
};
use document::objects::Dictionary;
use document::tables::{BlockRecord, DimStyle};
use document::types::{Handle, Vector3};
use document::EntityType;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn tab(app: &OpenCADStudio) -> usize {
    app.active_tab
}

fn line(start: [f64; 3], end: [f64; 3]) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(start[0], start[1], start[2]),
        Vector3::new(end[0], end[1], end[2]),
    ))
}

/// One block definition holding a single LINE (0,0)-(1,0).
fn define_block(app: &mut OpenCADStudio, name: &str) -> Handle {
    let i = tab(app);
    app.tabs[i].scene.define_block_raw(
        name,
        Vector3::ZERO,
        vec![line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])],
    );
    record_handle(app, name)
}

/// A block definition built by hand, so `*` / xref / layout records can be
/// named exactly (the codec's table does not police the `*` prefix).
fn define_raw_block(app: &mut OpenCADStudio, name: &str, mut record: BlockRecord) -> Handle {
    let i = tab(app);
    let doc = &mut app.tabs[i].scene.session.document;
    let next = doc.next_handle();
    let br = Handle::new(next);
    let block = Handle::new(next + 1);
    let end = Handle::new(next + 2);
    record.handle = br;
    record.block_entity_handle = block;
    record.block_end_handle = end;
    doc.block_records.add(record).unwrap();
    let mut marker = BlockEntity::new(name, Vector3::ZERO);
    marker.common.handle = block;
    marker.common.owner_handle = br;
    doc.add_entity(EntityType::Block(marker)).unwrap();
    let mut block_end = BlockEnd::new();
    block_end.common.handle = end;
    block_end.common.owner_handle = br;
    doc.add_entity(EntityType::BlockEnd(block_end)).unwrap();
    let mut entity = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
    entity.common.owner_handle = br;
    doc.add_entity(EntityType::Line(entity)).unwrap();
    br
}

fn record_handle(app: &OpenCADStudio, name: &str) -> Handle {
    app.tabs[tab(app)]
        .scene
        .session.document
        .block_records
        .get(name)
        .map(|r| r.handle)
        .unwrap_or_else(|| panic!("block {name} is not defined"))
}

fn record_exists(app: &OpenCADStudio, name: &str) -> bool {
    app.tabs[tab(app)]
        .scene
        .session.document
        .block_records
        .get(name)
        .is_some()
}

fn add_insert(app: &mut OpenCADStudio, block: &str) -> Handle {
    let i = tab(app);
    let insert = Insert::new(block.to_string(), Vector3::new(5.0, 5.0, 0.0));
    app.tabs[i].scene.add_entity(EntityType::Insert(insert))
}

/// INSERTs of any kind referencing `name`, in model space and inside block
/// definitions alike (the document's flat entity list).
fn insert_count(app: &OpenCADStudio, name: &str) -> usize {
    app.tabs[tab(app)]
        .scene
        .session.document
        .entities()
        .filter(
            |e| matches!(e, EntityType::Insert(ins) if ins.block_name.eq_ignore_ascii_case(name)),
        )
        .count()
}

fn entity_count(app: &OpenCADStudio) -> usize {
    app.tabs[tab(app)].scene.session.document.entities().count()
}

fn errors(app: &OpenCADStudio) -> Vec<String> {
    app.command_line
        .history
        .iter()
        .filter(|entry| entry.kind == crate::ui::command_line::EntryKind::Error)
        .map(|entry| entry.text.clone())
        .collect()
}

fn outputs(app: &OpenCADStudio) -> Vec<String> {
    app.command_line
        .history
        .iter()
        .filter(|entry| entry.kind == crate::ui::command_line::EntryKind::Output)
        .map(|entry| entry.text.clone())
        .collect()
}

/// The label of the step a path pushed. `push_undo_snapshot` parks the entry
/// in `history.pending` until something finishes it, so a fresh step may not
/// be on the stack yet.
fn last_undo_label(app: &OpenCADStudio) -> Option<String> {
    let history = &app.tabs[tab(app)].history;
    history
        .undo_stack
        .last()
        .map(|snapshot| snapshot.label().to_string())
        .or_else(|| {
            history
                .pending
                .as_ref()
                .map(|pending| pending.label.to_string())
        })
}

fn undo_entry_count(app: &OpenCADStudio) -> usize {
    let history = &app.tabs[tab(app)].history;
    history.undo_stack.len() + usize::from(history.pending.is_some())
}

fn undo(app: &mut OpenCADStudio) {
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
}

// ── scenario fixtures ────────────────────────────────────────────────────

/// 1 unreferenced block.
fn fixture_unreferenced(app: &mut OpenCADStudio) -> String {
    let name = "BO_ONE";
    define_block(app, name);
    name.to_string()
}

/// 1b a second unreferenced block under a different name, so a rename
/// collision needs two distinct records.
fn fixture_other_unreferenced(app: &mut OpenCADStudio) -> String {
    let name = "BO_OTHER";
    define_block(app, name);
    name.to_string()
}

/// 2 referenced by a model-space INSERT.
fn fixture_model_space_reference(app: &mut OpenCADStudio) -> String {
    let name = "BO_TWO";
    define_block(app, name);
    add_insert(app, name);
    name.to_string()
}

/// 3 referenced only by an INSERT nested inside another definition.
fn fixture_nested_reference(app: &mut OpenCADStudio) -> String {
    let name = "BO_INNER";
    let outer = "BO_OUTER";
    define_block(app, name);
    let inner_insert = Insert::new(name.to_string(), Vector3::ZERO);
    let i = tab(app);
    app.tabs[i].scene.define_block_raw(
        outer,
        Vector3::ZERO,
        vec![EntityType::Insert(inner_insert)],
    );
    name.to_string()
}

/// 4 referenced by a dimension's arrow block (the dimension-style reference
/// family, the same relationship a table's anonymous block has with its
/// contents).
fn fixture_dimension_reference(app: &mut OpenCADStudio) -> String {
    let name = "BO_ARROW";
    let br = define_block(app, name);
    let i = tab(app);
    let mut style = DimStyle::new("BO_ARROWSTYLE");
    style.dimblk = br;
    app.tabs[i].scene.session.document.dim_styles.add(style).unwrap();
    let mut dimension =
        DimensionAligned::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dimension.base.style_name = "BO_ARROWSTYLE".to_string();
    app.tabs[i]
        .scene
        .add_entity(EntityType::Dimension(Box::new(Dimension::Aligned(
            dimension,
        ))));
    name.to_string()
}

/// 4b a dimension-style arrow block held by handle *and* by name, so a rename
/// has to follow the name-based reference too (a handle-based one survives on
/// its own).
fn fixture_dimension_name_reference(app: &mut OpenCADStudio) -> String {
    let name = "BO_ARROWNAME";
    let br = define_block(app, name);
    let i = tab(app);
    let mut style = DimStyle::new("BO_ARROWNAMESTYLE");
    style.dimblk = br;
    style.dimblk_name = name.to_string();
    app.tabs[i].scene.session.document.dim_styles.add(style).unwrap();
    let mut dimension =
        DimensionAligned::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dimension.base.style_name = "BO_ARROWNAMESTYLE".to_string();
    app.tabs[i]
        .scene
        .add_entity(EntityType::Dimension(Box::new(Dimension::Aligned(
            dimension,
        ))));
    name.to_string()
}

/// 6 a multi-leader's block content.
fn fixture_multileader_reference(app: &mut OpenCADStudio) -> String {
    let name = "BO_ML";
    let br = define_block(app, name);
    let i = tab(app);
    let mut leader = MultiLeader::new();
    leader.content_type = LeaderContentType::Block;
    leader.context.has_block_contents = true;
    leader.block_content_handle = Some(br);
    app.tabs[i]
        .scene
        .add_entity(EntityType::MultiLeader(Box::new(leader)));
    name.to_string()
}

/// 5 anonymous block, unreferenced.
fn fixture_anonymous(app: &mut OpenCADStudio) -> String {
    let name = "*BO_ANON";
    define_raw_block(app, name, BlockRecord::new(name.to_string()));
    name.to_string()
}

/// 8 a layout (*) block record, under the name the table stores it as (the
/// service reports the stored name in its messages).
fn fixture_layout(app: &mut OpenCADStudio) -> String {
    app.tabs[tab(app)]
        .scene
        .session.document
        .block_records
        .get("*Model_Space")
        .map(|record| record.name.clone())
        .expect("a model space record")
}

/// 9 xref block.
fn fixture_xref(app: &mut OpenCADStudio) -> String {
    let name = "BO_XREF";
    define_block(app, name);
    let i = tab(app);
    app.tabs[i]
        .scene
        .session.document
        .block_records
        .get_mut(name)
        .unwrap()
        .flags
        .is_xref = true;
    name.to_string()
}

/// 10 a dynamic block: the record's extension dictionary carries an
/// `ACAD_ENHANCEDBLOCK` entry whose variants dictionary sources a `*U`
/// anonymous record. Both records must survive every delete path, and PURGE
/// while anything references either of them.
fn attach_dynamic_block(app: &mut OpenCADStudio, record: &str) -> (Handle, Handle) {
    let record_handle = record_handle(app, record);
    // The *U anonymous record the variants dictionary sources.
    let variant_handle = define_raw_block(
        app,
        "*U_BO_VARIANT",
        BlockRecord::new("*U_BO_VARIANT".to_string()),
    );
    let i = tab(app);
    let doc = &mut app.tabs[i].scene.session.document;
    let xdict = doc.allocate_handle();
    let variants = doc.allocate_handle();
    let mut dictionary = Dictionary::new();
    dictionary.handle = xdict;
    dictionary.owner = record_handle;
    dictionary.add_entry("ACAD_ENHANCEDBLOCK", variants);
    doc.objects
        .insert(xdict, document::objects::ObjectType::Dictionary(dictionary));
    let mut variants_dictionary = Dictionary::new();
    variants_dictionary.handle = variants;
    variants_dictionary.owner = xdict;
    variants_dictionary.add_entry("VisibilityState1", variant_handle);
    doc.objects.insert(
        variants,
        document::objects::ObjectType::Dictionary(variants_dictionary),
    );
    (record_handle, variant_handle)
}

/// A fixture dynamic block: `BO_DYN` plus its `*U` variant record.
fn fixture_dynamic_block(app: &mut OpenCADStudio) -> String {
    let name = "BO_DYN";
    define_block(app, name);
    attach_dynamic_block(app, name);
    name.to_string()
}

// ── path drivers ─────────────────────────────────────────────────────────

fn palette_remove(app: &mut OpenCADStudio, name: &str) {
    let _ = app.on_block_palette(crate::ui::window::block_palette::BlockPaletteMsg::Menu(
        crate::ui::window::block_palette::Item::Current(name.to_string()),
        crate::ui::window::block_palette::MenuAction::Remove,
    ));
}

#[cfg(not(target_arch = "wasm32"))]
fn plugin_block_delete(app: &mut OpenCADStudio, name: &str) -> Result<Handle, String> {
    use ocs_plugin_api::host::TableOperation;
    let i = tab(app);
    let mut host = crate::app::plugin_host::HostSession::new(app, i);
    host.table_operation(TableOperation::BlockDelete {
        name: name.to_string(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn plugin_block_rename(app: &mut OpenCADStudio, from: &str, to: &str) -> Result<Handle, String> {
    use ocs_plugin_api::host::TableOperation;
    let i = tab(app);
    let mut host = crate::app::plugin_host::HostSession::new(app, i);
    host.table_operation(TableOperation::BlockRename {
        from: from.to_string(),
        to: to.to_string(),
    })
}

fn control_request(app: &mut OpenCADStudio, mut req: serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let state = app.control_state();
    req["protocol"] = json!(1);
    req["document_id"] = state["document_id"].clone();
    req["revision"] = state["revision"].clone();
    req["client_id"] = json!("test");
    if req.get("request_id").is_none() {
        let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        req["request_id"] = json!(format!("req-{id}"));
    }
    let (response, task) = app.control_request(req.clone());
    app.drive_headless_task(task).unwrap();
    if matches!(response["status"].as_str(), Some("accepted" | "running")) {
        app.control_request(json!({"op":"operation","request_id":req["request_id"]}))
            .0
    } else {
        response
    }
}

fn mcp_block_delete(app: &mut OpenCADStudio, name: &str) -> serde_json::Value {
    use serde_json::json;
    let req = json!({"op":"block_delete","name":name});
    control_request(app, req)
}

/// `"force": true` — the protocol change: it erases the
/// referencing INSERTs in the same undo step instead of refusing.
fn mcp_block_delete_forced(app: &mut OpenCADStudio, name: &str) -> serde_json::Value {
    use serde_json::json;
    let req = json!({"op":"block_delete","name":name,"force":true});
    control_request(app, req)
}

fn begin_bedit(app: &mut OpenCADStudio, handle: Handle) {
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", handle.value()));
}

/// The exact text the shared service formatter produces, asserted by every
/// path so the matrix cannot drift apart again.
fn referenced_text(name: &str, count: usize) -> String {
    format!("block \"{name}\" is referenced {count} time(s) in the drawing and cannot be removed")
}

/// What the command line shows for one of the service's messages: the text
/// itself plus the `INVALID:` decoration `CommandLine::push_error` adds. The
/// palette and `RENAME` print through that line, so their cells carry the
/// decoration; the plugin and control paths hand the raw text back.
fn command_line_error(text: &str) -> String {
    format!("✕ INVALID: {text}")
}

fn bedit_open(app: &OpenCADStudio) -> bool {
    app.tabs[tab(app)].scene.block_edit.block_edit_block.is_some()
}

// ── command line: RENAME ─────────────────────────────────────────────────

#[test]
fn locked_rename_block_repoints_inserts_and_undo_restores_the_name() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} BO_ONE_RENAMED"));
    assert!(
        !errors(&app).iter().any(|e| e.contains("RENAME")),
        "unexpected RENAME error: {:?}",
        errors(&app)
    );
    assert!(record_exists(&app, "BO_ONE_RENAMED"));
    assert!(!record_exists(&app, &name));
    let repointed = app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(insert)
        .and_then(|e| match e {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        });
    assert_eq!(repointed.as_deref(), Some("BO_ONE_RENAMED"));
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Rename block BO_ONE to BO_ONE_RENAMED")
    );
    assert!(
        outputs(&app)
            .iter()
            .any(|o| o.contains("RENAME") && o.contains("BO_ONE_RENAMED")),
        "no RENAME success line: {:?}",
        outputs(&app)
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
    assert!(!record_exists(&app, "BO_ONE_RENAMED"));
    let restored = app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(insert)
        .and_then(|e| match e {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        });
    assert_eq!(restored.as_deref(), Some(name.as_str()));
}

#[test]
fn locked_rename_to_an_existing_name_is_refused_with_the_shared_text_leaving_no_undo_entry() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let other = fixture_other_unreferenced(&mut app);
    let before = undo_entry_count(&app);
    let insert_count_before = insert_count(&app, &name);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} {other}"));
    assert!(record_exists(&app, &name));
    assert!(record_exists(&app, &other));
    assert_eq!(insert_count(&app, &name), insert_count_before);
    assert_eq!(
        undo_entry_count(&app),
        before,
        "a refused RENAME must not leave an undo entry"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{other}\" already exists"
        ))]
    );
    assert!(
        !outputs(&app).iter().any(|o| o.contains("RENAME")),
        "a success line was printed for a refused rename: {:?}",
        outputs(&app)
    );
}

#[test]
fn locked_rename_to_an_invalid_name_is_refused_with_the_shared_text() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let before = undo_entry_count(&app);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} bad/name"));
    assert!(record_exists(&app, &name));
    assert!(!record_exists(&app, "bad/name"));
    assert_eq!(undo_entry_count(&app), before);
    assert_eq!(
        errors(&app),
        vec![command_line_error("a block name cannot contain '/'")]
    );
}

/// A rename follows a name-based reference wherever it sits: an INSERT nested
/// inside another definition repoints like a model-space one.
#[test]
fn locked_rename_follows_an_insert_nested_inside_another_definition() {
    let mut app = app();
    let name = fixture_nested_reference(&mut app);
    let nested = app.tabs[tab(&app)]
        .scene
        .session.document
        .entities()
        .find(|e| matches!(e, EntityType::Insert(ins) if ins.block_name == name))
        .map(|e| e.common().handle)
        .expect("the nested INSERT");
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} BO_INNER_RENAMED"));
    assert!(record_exists(&app, "BO_INNER_RENAMED"));
    assert!(!record_exists(&app, &name));
    let repointed = app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(nested)
        .and_then(|e| match e {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        });
    assert_eq!(repointed.as_deref(), Some("BO_INNER_RENAMED"));
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Rename block BO_INNER to BO_INNER_RENAMED")
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
    let restored = app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(nested)
        .and_then(|e| match e {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        });
    assert_eq!(restored.as_deref(), Some(name.as_str()));
}

/// A dimension-style arrow block held by name follows the rename too; the
/// handle-based reference keeps working because the record keeps its handle.
#[test]
fn locked_rename_repoints_a_dimension_arrow_block_name() {
    let mut app = app();
    let name = fixture_dimension_name_reference(&mut app);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} BO_ARROWNAME_NEW"));
    assert!(record_exists(&app, "BO_ARROWNAME_NEW"));
    assert!(!record_exists(&app, &name));
    let i = tab(&app);
    let style = app.tabs[i]
        .scene
        .session.document
        .dim_styles
        .get("BO_ARROWNAMESTYLE")
        .unwrap();
    assert_eq!(style.dimblk_name, "BO_ARROWNAME_NEW");
    assert!(
        style.dimblk.is_valid(),
        "the handle-based arrow was dropped"
    );
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Rename block BO_ARROWNAME to BO_ARROWNAME_NEW")
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
    assert_eq!(
        app.tabs[tab(&app)]
            .scene
            .session.document
            .dim_styles
            .get("BO_ARROWNAMESTYLE")
            .unwrap()
            .dimblk_name,
        name
    );
}

/// A rename refuses the protected records with the shared text, one refusal
/// per record and no undo entry for either.
#[test]
fn locked_rename_refuses_anonymous_and_layout_records_with_the_shared_text() {
    let mut app = app();
    let anonymous = fixture_anonymous(&mut app);
    let layout = fixture_layout(&mut app);
    let before = undo_entry_count(&app);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {anonymous} BO_NEW"));
    let _ = app.dispatch_command(&format!("RENAME BLOCK {layout} BO_NEW"));
    assert!(record_exists(&app, &anonymous));
    assert!(record_exists(&app, &layout));
    assert!(!record_exists(&app, "BO_NEW"));
    assert_eq!(undo_entry_count(&app), before);
    assert_eq!(
        errors(&app),
        vec![
            command_line_error(&format!("block \"{anonymous}\" is an anonymous block")),
            command_line_error(&format!(
                "block \"{layout}\" is a model or paper space layout record"
            )),
        ]
    );
}

/// A rename refuses a block with an open BEDIT session, whatever the new name.
/// V7: the RENAME verb itself is refused at the command choke point while a
/// session is open; the block service keeps its own refusal as defense in
/// depth for the non-command paths (control op, palette).
#[test]
fn locked_rename_refuses_a_block_with_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    let before = undo_entry_count(&app);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} BO_ONE_RENAMED"));
    assert!(record_exists(&app, &name));
    assert!(!record_exists(&app, "BO_ONE_RENAMED"));
    assert_eq!(undo_entry_count(&app), before);
    assert_eq!(
        errors(&app),
        vec![command_line_error(
            "RENAME command not allowed in block editor"
        )]
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

/// A handle-based reference (a multi-leader's block content, a
/// dimension-style arrow handle) does not block a rename: the record keeps its
/// handle, so the reference keeps resolving.
#[test]
fn locked_rename_succeeds_when_only_a_handle_based_reference_exists() {
    let mut app = app();
    let name = fixture_multileader_reference(&mut app);
    let _ = app.dispatch_command(&format!("RENAME BLOCK {name} BO_ML_RENAMED"));
    assert!(record_exists(&app, "BO_ML_RENAMED"));
    assert!(!record_exists(&app, &name));
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Rename block BO_ML to BO_ML_RENAMED")
    );
    let content = app.tabs[tab(&app)]
        .scene
        .session.document
        .entities()
        .find_map(|e| match e {
            EntityType::MultiLeader(ml) => ml.block_content_handle,
            _ => None,
        })
        .expect("the multi-leader's block content");
    let renamed = app.tabs[tab(&app)]
        .scene
        .session.document
        .block_records
        .get("BO_ML_RENAMED")
        .unwrap();
    assert_eq!(
        renamed.handle, content,
        "the handle-based reference no longer resolves"
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
}

#[test]
fn documenting_command_line_has_no_block_definition_delete() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let before = undo_entry_count(&app);
    for command in ["DELETE", "BDELETE", "BLOCKDELETE", "PURGEBLOCK"] {
        let _ = app.dispatch_command(command);
    }
    assert!(
        record_exists(&app, &name),
        "a command-line block delete would have removed {name}"
    );
    assert_eq!(
        undo_entry_count(&app),
        before,
        "no command created an undo entry for a block delete"
    );
    assert!(insert_count(&app, &name) > 0);
    // read from code: DELETE is a shortcut for DELETESELECTED
    // (src/app/shortcuts.rs:50) and ERASE erases selected entities
    // (src/app/commands/draw.rs:933); no command name deletes a definition.
}

// ── Blocks palette ───────────────────────────────────────────────────────

#[test]
fn locked_palette_remove_deletes_an_unreferenced_block_with_a_delete_undo_label() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    palette_remove(&mut app, &name);
    assert!(!record_exists(&app, &name), "the definition survived");
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Delete block BO_ONE")
    );
    assert!(
        outputs(&app).iter().any(|o| o.contains("removed")),
        "no palette success line: {:?}",
        outputs(&app)
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
}

#[test]
fn locked_palette_remove_refuses_a_model_space_referenced_block() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let entities_before = entity_count(&app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(record_exists(&app, &name), "the definition was removed");
    assert_eq!(insert_count(&app, &name), 1, "the INSERT was erased");
    assert_eq!(entity_count(&app), entities_before);
    assert_eq!(
        undo_entry_count(&app),
        undo_before,
        "an undo entry was pushed"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&referenced_text(&name, 1))],
        "the palette must show the shared refusal text"
    );
}

#[test]
fn locked_palette_remove_refuses_a_block_referenced_from_inside_a_definition() {
    let mut app = app();
    let name = fixture_nested_reference(&mut app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 1);
    assert_eq!(undo_entry_count(&app), undo_before);
    assert_eq!(
        errors(&app),
        vec![command_line_error(&referenced_text(&name, 1))],
        "a nested INSERT is a reference like any other"
    );
}

#[test]
fn locked_palette_remove_refuses_a_multileader_block_content_reference() {
    let mut app = app();
    let name = fixture_multileader_reference(&mut app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(record_exists(&app, &name));
    assert_eq!(
        errors(&app),
        vec![command_line_error(&referenced_text(&name, 1))],
        "a multi-leader's block content is a reference like any other"
    );
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[test]
fn locked_palette_remove_refuses_a_dimension_arrow_block_reference() {
    let mut app = app();
    let name = fixture_dimension_reference(&mut app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(
        record_exists(&app, &name),
        "the palette deleted a block a dimension style still points at"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&referenced_text(&name, 2))],
        "the dimension's arrow-block handle and the picture are references"
    );
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[test]
fn locked_palette_remove_refuses_an_anonymous_block() {
    let mut app = app();
    let name = fixture_anonymous(&mut app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(
        record_exists(&app, &name),
        "the palette deleted an anonymous block"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{name}\" is an anonymous block"
        ))]
    );
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[test]
fn locked_palette_remove_refuses_the_model_space_record() {
    let mut app = app();
    let name = fixture_layout(&mut app);
    palette_remove(&mut app, &name);
    assert!(
        record_exists(&app, &name),
        "the palette removed the model space record"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{name}\" is a model or paper space layout record"
        ))]
    );
}

#[test]
fn locked_palette_remove_refuses_an_xref_block() {
    let mut app = app();
    let name = fixture_xref(&mut app);
    palette_remove(&mut app, &name);
    assert!(record_exists(&app, &name), "the palette deleted the xref");
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{name}\" is an externally referenced block"
        ))]
    );
}

#[test]
fn locked_palette_remove_refuses_a_dynamic_block() {
    let mut app = app();
    let name = fixture_dynamic_block(&mut app);
    let undo_before = undo_entry_count(&app);
    palette_remove(&mut app, &name);
    assert!(
        record_exists(&app, &name),
        "the palette deleted a dynamic block"
    );
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{name}\" holds dynamic-block data"
        ))]
    );
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[test]
fn locked_palette_remove_refuses_a_block_with_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    assert!(bedit_open(&app), "BEDIT did not start");
    let undo_before = undo_entry_count(&app);
    // The session is the reason for the refusal, not the INSERT it edits.
    palette_remove(&mut app, &name);
    assert!(record_exists(&app, &name));
    assert_eq!(undo_entry_count(&app), undo_before);
    assert_eq!(
        errors(&app),
        vec![command_line_error(&format!(
            "block \"{name}\" is open in the block editor; close the editor first"
        ))]
    );
}

/// Switching replaces the open session; the active definition stays protected.
#[test]
fn locked_palette_remove_refuses_the_open_block_after_switching() {
    let mut app = app();
    let inner = "BO_NEST_INNER";
    define_block(&mut app, inner);
    let outer = "BO_NEST_OUTER";
    let nested_insert = Insert::new(inner.to_string(), Vector3::ZERO);
    let i = tab(&app);
    app.tabs[i].scene.define_block_raw(
        outer,
        Vector3::ZERO,
        vec![EntityType::Insert(nested_insert)],
    );
    let outer_reference = add_insert(&mut app, outer);
    let inner_reference = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find(|e| matches!(e, EntityType::Insert(ins) if ins.block_name == inner))
        .map(|e| e.common().handle)
        .expect("the nested INSERT");
    begin_bedit(&mut app, outer_reference);
    begin_bedit(&mut app, inner_reference);
    assert_eq!(
        app.tabs[tab(&app)].block_edits.len(),
        1,
        "switching must keep one session"
    );
    for name in [inner] {
        palette_remove(&mut app, name);
        assert!(record_exists(&app, name), "{name} went while open");
        let expected = command_line_error(&format!(
            "block \"{name}\" is open in the block editor; close the editor first"
        ));
        assert_eq!(
            errors(&app).last(),
            Some(&expected),
            "{name} was refused with the wrong text"
        );
    }
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

// ── plugin API ───────────────────────────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_removes_an_unreferenced_block_and_undo_restores_it() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let before = entity_count(&app);
    assert!(plugin_block_delete(&mut app, &name).is_ok());
    assert!(!record_exists(&app, &name));
    assert!(entity_count(&app) < before, "the block's entities survived");
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Delete block BO_ONE")
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_refuses_a_model_space_reference() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let undo_before = undo_entry_count(&app);
    let err = plugin_block_delete(&mut app, &name).expect_err("should refuse");
    assert_eq!(err, referenced_text(&name, 1));
    assert!(record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 1);
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_refuses_a_block_referenced_only_inside_a_definition() {
    let mut app = app();
    let name = fixture_nested_reference(&mut app);
    let err = plugin_block_delete(&mut app, &name).expect_err("should refuse");
    assert_eq!(err, referenced_text(&name, 1));
    assert!(record_exists(&app, &name));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_refuses_a_dimension_arrow_block() {
    let mut app = app();
    let name = fixture_dimension_reference(&mut app);
    let err = plugin_block_delete(&mut app, &name).expect_err("should refuse");
    assert_eq!(err, referenced_text(&name, 2));
    assert!(record_exists(&app, &name));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_refuses_anonymous_layout_and_xref_blocks() {
    let mut app = app();
    let anonymous = fixture_anonymous(&mut app);
    let err = plugin_block_delete(&mut app, &anonymous).expect_err("should refuse");
    assert_eq!(err, format!("block \"{anonymous}\" is an anonymous block"));
    assert!(record_exists(&app, &anonymous));

    let xref = fixture_xref(&mut app);
    let err = plugin_block_delete(&mut app, &xref).expect_err("should refuse");
    assert_eq!(
        err,
        format!("block \"{xref}\" is an externally referenced block")
    );
    assert!(record_exists(&app, &xref));

    let layout = fixture_layout(&mut app);
    let err = plugin_block_delete(&mut app, &layout).expect_err("should refuse");
    assert_eq!(
        err,
        format!("block \"{layout}\" is a model or paper space layout record")
    );
    assert!(record_exists(&app, &layout));
}

/// The plugin API renames through the same service, so its refusals carry the
/// same text as the command line's and the palette's.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_rename_refuses_anonymous_layout_and_xref_records() {
    let mut app = app();
    let anonymous = fixture_anonymous(&mut app);
    let err =
        plugin_block_rename(&mut app, &anonymous, "BO_PLUGIN_RENAMED").expect_err("should refuse");
    assert_eq!(err, format!("block \"{anonymous}\" is an anonymous block"));

    let xref = fixture_xref(&mut app);
    let err = plugin_block_rename(&mut app, &xref, "BO_PLUGIN_RENAMED").expect_err("should refuse");
    assert_eq!(
        err,
        format!("block \"{xref}\" is an externally referenced block")
    );

    let layout = fixture_layout(&mut app);
    let err =
        plugin_block_rename(&mut app, &layout, "BO_PLUGIN_RENAMED").expect_err("should refuse");
    assert_eq!(
        err,
        format!("block \"{layout}\" is a model or paper space layout record")
    );
    for name in [anonymous, xref, layout] {
        assert!(record_exists(&app, &name), "{name} was renamed");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_rename_follows_inserts_and_refuses_taken_or_invalid_names() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let insert = add_insert(&mut app, &name);
    let other = fixture_unreferenced(&mut app);
    assert!(plugin_block_rename(&mut app, &name, "BO_PLUGIN_RENAMED").is_ok());
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("Rename block BO_TWO to BO_PLUGIN_RENAMED")
    );
    assert!(!record_exists(&app, &name));
    let repointed = app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(insert)
        .and_then(|e| match e {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        });
    assert_eq!(repointed.as_deref(), Some("BO_PLUGIN_RENAMED"));

    let before = undo_entry_count(&app);
    let err = plugin_block_rename(&mut app, "BO_PLUGIN_RENAMED", &other)
        .expect_err("should refuse a taken name");
    assert_eq!(err, format!("block \"{other}\" already exists"));
    let err = plugin_block_rename(&mut app, "BO_PLUGIN_RENAMED", "bad/name")
        .expect_err("should refuse an invalid name");
    assert_eq!(err, "a block name cannot contain '/'");
    let err = plugin_block_rename(&mut app, "BO_PLUGIN_RENAMED", "")
        .expect_err("should refuse an empty name");
    assert_eq!(err, "a block name cannot be empty");
    assert_eq!(undo_entry_count(&app), before);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn locked_plugin_block_delete_refuses_a_block_with_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    // A BEDIT session can only be started on a reference, so insert one.
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    let err = plugin_block_delete(&mut app, &name).expect_err("should refuse");
    assert_eq!(
        err,
        format!("block \"{name}\" is open in the block editor; close the editor first")
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

// ── control ("MCP") block_delete ─────────────────────────────────────────

#[test]
fn locked_mcp_block_delete_refuses_a_referenced_block_without_force() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    add_insert(&mut app, &name);
    let undo_before = undo_entry_count(&app);
    let response = mcp_block_delete(&mut app, &name);
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["code"], "block_referenced", "{response}");
    assert_eq!(response["error"], referenced_text(&name, 2));
    assert!(record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 2);
    assert_eq!(undo_entry_count(&app), undo_before);
}

#[test]
fn locked_mcp_block_delete_with_force_erases_referencing_inserts_and_undo_restores_them() {
    let mut app = app();
    let name = fixture_model_space_reference(&mut app);
    let insert = add_insert(&mut app, &name);
    let response = mcp_block_delete_forced(&mut app, &name);
    assert_eq!(response["ok"], true, "{response}");
    assert!(!record_exists(&app, &name), "the definition survived");
    assert_eq!(insert_count(&app, &name), 0, "the INSERTs survived");
    assert!(app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(insert)
        .is_none());
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some(format!("Delete block {name}").as_str())
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 2);
    assert!(app.tabs[tab(&app)]
        .scene
        .session.document
        .get_entity(insert)
        .is_some());
}

#[test]
fn locked_mcp_block_delete_with_force_erases_inserts_nested_in_other_definitions() {
    let mut app = app();
    let name = fixture_nested_reference(&mut app);
    let response = mcp_block_delete_forced(&mut app, &name);
    assert_eq!(response["ok"], true, "{response}");
    assert!(!record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 0, "the nested INSERT survived");
    undo(&mut app);
    assert!(record_exists(&app, &name));
    assert_eq!(insert_count(&app, &name), 1);
}

#[test]
fn locked_mcp_block_delete_refuses_layout_xref_and_anonymous_records() {
    let mut app = app();
    let layout = fixture_layout(&mut app);
    let response = mcp_block_delete(&mut app, &layout);
    assert_eq!(response["code"], "block_protected", "{response}");
    assert!(record_exists(&app, &layout));

    let xref = fixture_xref(&mut app);
    let response = mcp_block_delete_forced(&mut app, &xref);
    assert_eq!(response["code"], "block_protected", "{response}");
    assert!(record_exists(&app, &xref), "the xref definition survived");

    let anonymous = fixture_anonymous(&mut app);
    let response = mcp_block_delete_forced(&mut app, &anonymous);
    assert_eq!(response["code"], "block_protected", "{response}");
    assert!(record_exists(&app, &anonymous));
}

#[test]
fn locked_mcp_block_delete_refuses_a_dimension_arrow_block() {
    let mut app = app();
    let name = fixture_dimension_reference(&mut app);
    let response = mcp_block_delete(&mut app, &name);
    assert_eq!(response["code"], "block_referenced", "{response}");
    assert_eq!(response["error"], referenced_text(&name, 2), "{response}");
    assert!(record_exists(&app, &name));
    assert!(
        app.tabs[tab(&app)]
            .scene
            .session.document
            .dim_styles
            .iter()
            .any(|style| style.dimblk.is_valid()),
        "the dimension style kept its arrow block handle"
    );
}

#[test]
fn locked_mcp_block_delete_reports_an_unknown_block() {
    let mut app = app();
    let response = mcp_block_delete(&mut app, "BO_NOPE");
    assert_eq!(response["code"], "block_missing", "{response}");
}

#[test]
fn locked_mcp_block_delete_refuses_a_block_with_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    assert!(bedit_open(&app));
    let response = mcp_block_delete(&mut app, &name);
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["code"], "block_in_edit", "{response}");
    assert_eq!(
        response["error"],
        format!("block \"{name}\" is open in the block editor; close the editor first")
    );
    assert!(record_exists(&app, &name));
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

/// `force` erases referencing INSERTs, not the other protections: an open
/// BEDIT session still refuses.
#[test]
fn locked_mcp_block_delete_with_force_still_refuses_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    let response = mcp_block_delete_forced(&mut app, &name);
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["code"], "block_in_edit", "{response}");
    assert!(record_exists(&app, &name));
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

/// Control/MCP `entities_create` targets the definition open in the editor,
/// the same destination `run` already uses, and keeps the drawing's own undo
/// stack out of it.
#[test]
fn control_entities_create_lands_in_the_definition_open_in_the_editor() {
    use serde_json::json;
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    assert!(bedit_open(&app));
    let definition = record_handle(&app, &name);
    let depth = entity_count(&app);
    let main_depth = app.tabs[app.active_tab]
        .block_edit_history
        .as_ref()
        .map(|h| h.main.undo_stack.len())
        .unwrap_or(app.tabs[app.active_tab].history.undo_stack.len());
    let response = control_request(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Point","location":[5,5]}]}),
    );
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(entity_count(&app), depth + 1, "{response}");
    let created = Handle::new(
        u64::from_str_radix(response["result"]["handles"][0].as_str().unwrap(), 16).unwrap(),
    );
    let i = tab(&app);
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(created)
            .map(|entity| entity.common().owner_handle),
        Some(definition),
        "the entity must land inside the open definition"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&name)
            .unwrap()
            .entity_handles
            .contains(&created),
        "the definition must list the new child"
    );
    let main_depth_after = app.tabs[i]
        .block_edit_history
        .as_ref()
        .map(|h| h.main.undo_stack.len())
        .unwrap_or(app.tabs[i].history.undo_stack.len());
    assert_eq!(
        main_depth_after, main_depth,
        "no drawing undo entry may be pushed"
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
    assert!(
        app.tabs[i].scene.session.document.get_entity(created).is_none(),
        "discarding the session drops the added entity"
    );
}

/// A created INSERT naming the open definition would nest it inside itself;
/// the batch is refused whole, like the interactive insert path.
#[test]
fn control_entities_create_refuses_nesting_the_open_definition_inside_itself() {
    use serde_json::json;
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    let depth = entity_count(&app);
    let response = control_request(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Insert","block":name,"position":[0,0,0]}]}),
    );
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["code"], "block_cycle", "{response}");
    assert_eq!(
        entity_count(&app),
        depth,
        "nothing from the batch may be added"
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

/// A child of the definition open in the editor is an entity being authored —
/// selectable and grip-enumerable — while a child of a definition nested
/// inside it, and of any other definition, stays refused.
#[test]
fn definition_children_are_selectable_while_their_editor_is_open() {
    use serde_json::json;
    let mut app = app();
    define_block(&mut app, "BO_CLOSED");
    let closed = record_handle(&app, "BO_CLOSED");
    let closed_child = app.tabs[tab(&app)]
        .scene
        .session.document
        .entities()
        .find(|entity| entity.common().owner_handle == closed)
        .map(|entity| entity.common().handle)
        .expect("the closed definition has a child line");
    let name = "BO_ONE";
    {
        let i = tab(&app);
        app.tabs[i].scene.define_block_raw(
            name,
            Vector3::ZERO,
            vec![
                line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
                EntityType::Insert(Insert::new(
                    "BO_CLOSED".to_string(),
                    Vector3::new(2.0, 0.0, 0.0),
                )),
            ],
        );
    }
    let definition = record_handle(&app, name);
    let child = app.tabs[tab(&app)]
        .scene
        .session.document
        .entities()
        .find(|entity| {
            entity.common().owner_handle == definition && matches!(entity, EntityType::Line(_))
        })
        .map(|entity| entity.common().handle)
        .expect("the definition has a child line");
    let insert = add_insert(&mut app, name);
    begin_bedit(&mut app, insert);

    let response = control_request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", child.value())]}),
    );
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(
        response["state"]["selection"],
        json!([format!("{:X}", child.value())]),
        "{response}"
    );

    let grips = control_request(&mut app, json!({"op":"grips"}));
    assert_eq!(grips["ok"], true, "{grips}");
    assert!(
        grips["grips"]
            .as_array()
            .is_some_and(|grips| !grips.is_empty()),
        "the selected definition child must enumerate its grips: {grips}"
    );

    let response = control_request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", closed_child.value())]}),
    );
    assert_eq!(response["ok"], false, "{response}");
    assert!(
        response["error"]
            .as_str()
            .is_some_and(|error| error.contains("not selectable")),
        "{response}"
    );

    let _ = app.dispatch_command("BEDIT_DISCARD");
    let response = control_request(
        &mut app,
        json!({"op":"select","handles":[format!("{:X}", child.value())]}),
    );
    assert_eq!(response["ok"], false, "{response}");
    assert!(
        response["error"]
            .as_str()
            .is_some_and(|error| error.contains("not selectable")),
        "outside its session the child is not selectable: {response}"
    );
}

// ── PURGE ────────────────────────────────────────────────────────────────

#[test]
fn locked_purge_removes_an_unreferenced_block_and_undo_restores_it() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let before = entity_count(&app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(!record_exists(&app, &name), "the definition survived");
    assert!(entity_count(&app) < before);
    assert_eq!(last_undo_label(&app).as_deref(), Some("Purge"));
    assert!(
        outputs(&app).iter().any(|o| o.contains("PURGE:")),
        "no PURGE success line: {:?}",
        outputs(&app)
    );
    undo(&mut app);
    assert!(record_exists(&app, &name));
}

#[test]
fn locked_purge_keeps_unresolved_xref_dependent_symbols() {
    use document::tables::{Layer, LineType, TextStyle};
    let mut app = app();
    let i = tab(&app);
    let doc = &mut app.tabs[i].scene.session.document;
    for name in ["Grid Plan|GRID", "Unused"] {
        doc.layers.add(Layer::new(name)).unwrap();
    }
    doc.line_types
        .add(LineType::new("Grid Plan|DASHED"))
        .unwrap();
    doc.text_styles
        .add(TextStyle::new("Grid Plan|NOTES"))
        .unwrap();
    let _ = app.dispatch_command("PURGE ALL");
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.layers.get("Grid Plan|GRID").is_some());
    assert!(doc.line_types.get("Grid Plan|DASHED").is_some());
    assert!(doc.text_styles.get("Grid Plan|NOTES").is_some());
    assert!(
        doc.layers.get("Unused").is_none(),
        "a plain unused layer still purges"
    );
}

#[test]
fn purge_keeps_symbols_used_only_by_an_inserted_attribute() {
    use document::entities::AttributeEntity;
    use document::tables::{Layer, LineType, TextStyle};
    let mut app = app();
    let i = tab(&app);
    {
        let doc = &mut app.tabs[i].scene.session.document;
        doc.layers.add(Layer::new("TITLE")).unwrap();
        doc.line_types.add(LineType::new("TITLE_DASH")).unwrap();
        doc.text_styles.add(TextStyle::new("TITLE_TEXT")).unwrap();
    }
    define_block(&mut app, "BO_TITLE");
    let mut attribute = AttributeEntity::new("CLIENT".to_string(), "ACME".to_string());
    attribute.common.layer = "TITLE".to_string();
    attribute.common.linetype = "TITLE_DASH".to_string();
    attribute.text_style = "TITLE_TEXT".to_string();
    let mut insert = Insert::new("BO_TITLE".to_string(), Vector3::ZERO);
    insert.attributes.push(attribute);
    app.tabs[i].scene.add_entity(EntityType::Insert(insert));
    let _ = app.dispatch_command("PURGE ALL");
    let doc = &app.tabs[i].scene.session.document;
    assert!(
        doc.layers.get("TITLE").is_some(),
        "purged the attribute's layer"
    );
    assert!(
        doc.line_types.get("TITLE_DASH").is_some(),
        "purged the attribute's linetype"
    );
    assert!(
        doc.text_styles.get("TITLE_TEXT").is_some(),
        "purged the attribute's text style"
    );
}

#[test]
fn purge_keeps_the_current_layer_and_dimstyle_linetypes() {
    use document::tables::{Layer, LineType};
    let mut app = app();
    let i = tab(&app);
    {
        let doc = &mut app.tabs[i].scene.session.document;
        doc.layers.add(Layer::new("WORK")).unwrap();
        doc.header.current_layer_name = "WORK".to_string();
        let mut dash_type = LineType::new("DIM_DASH");
        dash_type.handle = doc.allocate_handle();
        let dash = dash_type.handle;
        doc.line_types.add(dash_type).unwrap();
        let mut style = DimStyle::new("BO_DASHED");
        style.dimltex1_handle = dash;
        doc.dim_styles.add(style).unwrap();
        doc.layers.add(Layer::new("Unused")).unwrap();
    }
    // ALL would purge the unused dimstyle first and its linetype with it.
    let _ = app.dispatch_command("PURGE LAYERS");
    let _ = app.dispatch_command("PURGE LINETYPES");
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.layers.get("WORK").is_some(), "purged the current layer");
    assert!(
        doc.line_types.get("DIM_DASH").is_some(),
        "purged a dimstyle's linetype"
    );
    assert!(
        doc.layers.get("Unused").is_none(),
        "a plain unused layer still purges"
    );
}

#[test]
fn purge_keeps_text_styles_used_only_by_leader_and_table_styles() {
    use document::objects::{MultiLeaderStyle, ObjectType, TableStyle};
    use document::tables::TextStyle;
    let mut app = app();
    let i = tab(&app);
    {
        let doc = &mut app.tabs[i].scene.session.document;
        let mut leader_text = TextStyle::new("LEADER_TEXT");
        leader_text.handle = doc.allocate_handle();
        let leader_text_handle = leader_text.handle;
        doc.text_styles.add(leader_text).unwrap();
        doc.text_styles.add(TextStyle::new("TABLE_TEXT")).unwrap();
        doc.text_styles.add(TextStyle::new("UNUSED_TEXT")).unwrap();
        let mut leader_style = MultiLeaderStyle::new("BO_LEADER");
        leader_style.handle = doc.allocate_handle();
        leader_style.text_style_handle = Some(leader_text_handle);
        doc.objects.insert(
            leader_style.handle,
            ObjectType::MultiLeaderStyle(Box::new(leader_style)),
        );
        let mut table_style = TableStyle::new("BO_TABLE");
        table_style.handle = doc.allocate_handle();
        table_style.data_row_style.text_style_name = "TABLE_TEXT".to_string();
        doc.objects
            .insert(table_style.handle, ObjectType::TableStyle(Box::new(table_style)));
    }
    // ALL would purge the unused styles first and their text styles with them.
    let _ = app.dispatch_command("PURGE STYLES");
    let doc = &app.tabs[i].scene.session.document;
    assert!(
        doc.text_styles.get("LEADER_TEXT").is_some(),
        "purged a multileader style's text style"
    );
    assert!(
        doc.text_styles.get("TABLE_TEXT").is_some(),
        "purged a table style's text style"
    );
    assert!(
        doc.text_styles.get("UNUSED_TEXT").is_none(),
        "a plain unused text style still purges"
    );
}

#[test]
fn locked_purge_keeps_a_model_space_referenced_block() {
    let mut app = app();
    let model_space = fixture_model_space_reference(&mut app);
    let dimension = fixture_dimension_reference(&mut app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        record_exists(&app, &model_space),
        "purged a model-space referenced block"
    );
    assert_eq!(insert_count(&app, &model_space), 1);
    assert!(
        record_exists(&app, &dimension),
        "purged a dimension arrow block"
    );
}

#[test]
fn locked_purge_removes_a_block_referenced_only_inside_an_unreferenced_definition() {
    // An INSERT inside an unreferenced definition is a reference like any
    // other, so the inner block is skipped on the first pass; the outer
    // definition goes (nothing references it), and only once it is gone does
    // the inner block qualify on the next pass. Both records end up removed,
    // exactly as before the shared service, but now for one shared reason.
    let mut app = app();
    let nested = fixture_nested_reference(&mut app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        !record_exists(&app, &nested),
        "the nested-only block was kept"
    );
    assert!(
        !record_exists(&app, "BO_OUTER"),
        "the outer definition was kept"
    );
    assert_eq!(insert_count(&app, &nested), 0);
}

#[test]
fn locked_purge_removes_an_unreferenced_anonymous_block() {
    let mut app = app();
    let name = fixture_anonymous(&mut app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(!record_exists(&app, &name), "the anonymous block survived");
}

/// The unsafe anonymous case: an INSERT references the anonymous record, so
/// PURGE keeps it exactly like any other referenced block.
#[test]
fn locked_purge_keeps_a_referenced_anonymous_block() {
    let mut app = app();
    let name = fixture_anonymous(&mut app);
    add_insert(&mut app, &name);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        record_exists(&app, &name),
        "purge removed a referenced anonymous block"
    );
    assert_eq!(insert_count(&app, &name), 1);
}

/// Nothing references the dynamic block or the `*U` record its variants
/// dictionary sources, so PURGE takes both, like any other unused block.
#[test]
fn locked_purge_removes_an_unreferenced_dynamic_block_and_its_u_variant() {
    let mut app = app();
    let name = fixture_dynamic_block(&mut app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        !record_exists(&app, &name),
        "the unused dynamic block was kept"
    );
    assert!(
        !record_exists(&app, "*U_BO_VARIANT"),
        "the *U record of the unused dynamic block was kept"
    );
}

/// An INSERT of the `*U` record keeps the dynamic block too: without the
/// dictionary walk the definition would qualify on its own.
#[test]
fn locked_purge_keeps_a_dynamic_block_whose_u_variant_is_referenced() {
    let mut app = app();
    let name = fixture_dynamic_block(&mut app);
    add_insert(&mut app, "*U_BO_VARIANT");
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        record_exists(&app, &name),
        "purged a dynamic block whose variant is in use"
    );
    assert!(
        record_exists(&app, "*U_BO_VARIANT"),
        "purged a referenced *U record"
    );
    assert_eq!(insert_count(&app, "*U_BO_VARIANT"), 1);
}

/// An INSERT of the dynamic block keeps its `*U` record too: without the
/// dictionary walk the anonymous record would qualify on its own.
#[test]
fn locked_purge_keeps_the_u_variant_of_a_referenced_dynamic_block() {
    let mut app = app();
    let name = fixture_dynamic_block(&mut app);
    add_insert(&mut app, &name);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(
        record_exists(&app, &name),
        "purged a referenced dynamic block"
    );
    assert!(
        record_exists(&app, "*U_BO_VARIANT"),
        "purged the *U record of a dynamic block in use"
    );
}

#[test]
fn locked_purge_keeps_xref_and_layout_records() {
    let mut app = app();
    let xref = fixture_xref(&mut app);
    let layout = fixture_layout(&mut app);
    let _ = app.dispatch_command("PURGE BLOCKS");
    assert!(record_exists(&app, &xref), "purged an xref definition");
    assert!(record_exists(&app, &layout), "purged a layout record");
}

#[test]
fn locked_purge_skips_a_block_with_an_open_bedit_session() {
    let mut app = app();
    let name = fixture_unreferenced(&mut app);
    let insert = add_insert(&mut app, &name);
    begin_bedit(&mut app, insert);
    let _ = app.dispatch_command("PURGE BLOCKS");
    // The BEDIT session's own reference keeps the block live through the
    // edited block record, so the purge sees it as reachable.
    assert!(record_exists(&app, &name));
    let _ = app.dispatch_command("BEDIT_DISCARD");
}

#[test]
fn locked_attedit_attribute_flags_cases() {
    use crate::ui::window::attribute_editor::AttrRow;
    use document::entities::{AttributeDefinition, AttributeEntity};
    use document::tables::BlockRecord;

    // Verify flag behavior in ATTEDIT conversion and apply:
    // 1. Normal attribute: editable, modifies value
    let mut normal_entity =
        AttributeEntity::new("NORM_TAG".to_string(), "original_norm".to_string());
    let normal_row = AttrRow {
        tag: "NORM_TAG".to_string(),
        prompt: "Enter norm:".to_string(),
        value: "edited_norm".to_string(),
        text_style: "STANDARD".to_string(),
        height: "2.5".to_string(),
        rotation: "0".to_string(),
        width_factor: "1".to_string(),
        oblique: "0".to_string(),
        h_align: document::entities::HorizontalAlignment::Left,
        v_align: document::entities::VerticalAlignment::Baseline,
        backwards: false,
        upside_down: false,
        layer: "0".to_string(),
        color: document::types::Color::ByLayer,
        linetype: "ByLayer".to_string(),
        line_weight: document::types::LineWeight::ByLayer,
        is_constant: false,
        index: 0,
        multiline: false,
        boundary_width: "0".to_string(),
        annotative: false,
        field: None,
        field_changed: false,
    };
    assert!(!normal_row.is_constant);

    // 2. Constant attribute: is_constant is true, apply ignores value edit
    let mut const_entity =
        AttributeEntity::new("CONST_TAG".to_string(), "original_const".to_string());
    const_entity.flags.constant = true;
    let mut const_row = normal_row.clone();
    const_row.tag = "CONST_TAG".to_string();
    const_row.value = "attempted_edit".to_string();
    const_row.is_constant = true;

    // 3. Invisible attribute: editable in ATTEDIT (flags.invisible is true, but is_constant is false)
    let mut invis_entity =
        AttributeEntity::new("INVIS_TAG".to_string(), "original_invis".to_string());
    invis_entity.flags.invisible = true;
    let mut invis_row = normal_row.clone();
    invis_row.tag = "INVIS_TAG".to_string();
    invis_row.value = "edited_invis".to_string();
    invis_row.is_constant = false;

    // 4. Preset attribute: editable in ATTEDIT (preset only affects initial insertion prompt)
    let mut preset_entity =
        AttributeEntity::new("PRESET_TAG".to_string(), "original_preset".to_string());
    preset_entity.flags.preset = true;
    let mut preset_row = normal_row.clone();
    preset_row.tag = "PRESET_TAG".to_string();
    preset_row.value = "edited_preset".to_string();
    preset_row.is_constant = false;

    // Verify metadata mapping from Document
    let mut doc = document::Document::new();
    let next = doc.next_handle();
    let br_h = Handle::new(next);
    let mut br = BlockRecord::new("FLAG_BLOCK");
    br.handle = br_h;
    br.block_entity_handle = Handle::new(next + 1);
    br.block_end_handle = Handle::new(next + 2);

    let mut ad_norm = AttributeDefinition::new(
        "NORM_TAG".to_string(),
        "Enter norm:".to_string(),
        "def".to_string(),
    );
    let mut ad_const = AttributeDefinition::new(
        "CONST_TAG".to_string(),
        "Enter const:".to_string(),
        "def".to_string(),
    );
    ad_const.flags.constant = true;
    let mut ad_invis = AttributeDefinition::new(
        "INVIS_TAG".to_string(),
        "Enter invis:".to_string(),
        "def".to_string(),
    );
    ad_invis.flags.invisible = true;
    let mut ad_preset = AttributeDefinition::new(
        "PRESET_TAG".to_string(),
        "Enter preset:".to_string(),
        "def".to_string(),
    );
    ad_preset.flags.preset = true;

    let h1 = Handle::new(next + 3);
    let h2 = Handle::new(next + 4);
    let h3 = Handle::new(next + 5);
    let h4 = Handle::new(next + 6);
    ad_norm.common.handle = h1;
    ad_const.common.handle = h2;
    ad_invis.common.handle = h3;
    ad_preset.common.handle = h4;
    br.entity_handles = vec![h1, h2, h3, h4];

    doc.block_records.add(br).unwrap();
    doc.add_entity(EntityType::AttributeDefinition(ad_norm))
        .unwrap();
    doc.add_entity(EntityType::AttributeDefinition(ad_const))
        .unwrap();
    doc.add_entity(EntityType::AttributeDefinition(ad_invis))
        .unwrap();
    doc.add_entity(EntityType::AttributeDefinition(ad_preset))
        .unwrap();

    let meta = crate::app::update::command::block_attr_meta(&doc, "FLAG_BLOCK");
    assert!(!meta.get("NORM_TAG").unwrap().constant);
    assert!(meta.get("CONST_TAG").unwrap().constant);
    assert!(!meta.get("INVIS_TAG").unwrap().constant);
    assert!(!meta.get("PRESET_TAG").unwrap().constant);

    // Test conversion from AttributeEntity to AttrRow
    let r_norm = crate::app::update::command::attr_row_from_entity(&normal_entity, &meta);
    assert!(!r_norm.is_constant);
    assert_eq!(r_norm.prompt, "Enter norm:");

    let r_const = crate::app::update::command::attr_row_from_entity(&const_entity, &meta);
    assert!(r_const.is_constant);
    assert_eq!(r_const.prompt, "Enter const:");

    let r_invis = crate::app::update::command::attr_row_from_entity(&invis_entity, &meta);
    assert!(!r_invis.is_constant);
    assert_eq!(r_invis.prompt, "Enter invis:");

    let r_preset = crate::app::update::command::attr_row_from_entity(&preset_entity, &meta);
    assert!(!r_preset.is_constant);
    assert_eq!(r_preset.prompt, "Enter preset:");

    // Test apply_attr_row behavior on constant vs non-constant
    // Normal: applies
    let mut edited_norm_row = r_norm.clone();
    edited_norm_row.value = "edited_norm".to_string();
    assert!(crate::app::update::command::apply_attr_row(
        &mut normal_entity,
        &edited_norm_row
    ));
    assert_eq!(normal_entity.get_value(), "edited_norm");

    // Constant: ignores value change!
    let mut edited_const_row = r_const.clone();
    edited_const_row.value = "attempted_edit".to_string();
    assert!(!crate::app::update::command::apply_attr_row(
        &mut const_entity,
        &edited_const_row
    ));
    assert_eq!(const_entity.get_value(), "original_const");

    // Invisible: applies
    let mut edited_invis_row = r_invis.clone();
    edited_invis_row.value = "edited_invis".to_string();
    assert!(crate::app::update::command::apply_attr_row(
        &mut invis_entity,
        &edited_invis_row
    ));
    assert_eq!(invis_entity.get_value(), "edited_invis");

    // Preset: applies
    let mut edited_preset_row = r_preset.clone();
    edited_preset_row.value = "edited_preset".to_string();
    assert!(crate::app::update::command::apply_attr_row(
        &mut preset_entity,
        &edited_preset_row
    ));
    assert_eq!(preset_entity.get_value(), "edited_preset");
}

#[test]
fn locked_bedit_insert_refuses_cycle() {
    let mut app = app();
    let name_a = "BEDIT_CYC_A";
    let name_b = "BEDIT_CYC_B";

    define_block(&mut app, name_a);

    // B contains an insert of A
    let ins_a = Insert::new(name_a.to_string(), Vector3::ZERO);
    let i = tab(&app);
    app.tabs[i]
        .scene
        .define_block_raw(name_b, Vector3::ZERO, vec![EntityType::Insert(ins_a)]);

    // Now open BEDIT for block A
    let insert_a = add_insert(&mut app, name_a);
    begin_bedit(&mut app, insert_a);
    assert!(bedit_open(&app));

    // Try committing an INSERT of B into A inside BEDIT space:
    // Inserting B into A would create A -> B -> A cycle
    let _ = app.dispatch_command("-INSERT");
    let mut feed = |text: &str| {
        let _ = app.update(crate::app::Message::CommandInput(text.to_string()));
        let _ = app.update(crate::app::Message::CommandLine(CommandLineMsg::Submit));
    };
    feed(name_b);
    feed("0,0");
    feed("1");
    feed("1");
    feed("0");

    // Verify refusal error on command line
    let errs = errors(&app);
    assert!(
        errs.iter()
            .any(|e| e.contains("circular dependency detected")),
        "expected cycle error in errors: {errs:?}"
    );

    let _ = app.dispatch_command("BEDIT_DISCARD");
}

#[test]
fn blocks_stay_readable_while_a_definition_is_open_in_the_editor() {
    use serde_json::json;
    let mut app = app();
    define_block(&mut app, "BEDIT_READ");
    let insert = add_insert(&mut app, "BEDIT_READ");
    begin_bedit(&mut app, insert);
    assert!(bedit_open(&app));

    // An unscoped read answers for the drawing, not for the definition tab.
    let blocks = control_request(&mut app, json!({"op":"blocks","names":["*"]}));
    assert_eq!(blocks["ok"], json!(true), "{blocks}");
    assert_eq!(blocks["count"], json!(1), "{blocks}");
    assert_eq!(
        blocks["blocks"][0]["handle"],
        json!(format!("{:X}", insert.value())),
        "{blocks}"
    );

    // An explicit scope still means the space being edited.
    let active = control_request(&mut app, json!({"op":"blocks","scope":"active_space"}));
    assert_eq!(active["count"], json!(0), "{active}");
}

#[test]
fn state_names_the_definition_open_in_the_editor() {
    use serde_json::json;
    let mut app = app();
    define_block(&mut app, "BEDIT_STATE");
    let insert = add_insert(&mut app, "BEDIT_STATE");
    assert_eq!(app.control_state()["block_editor"], json!(null));
    begin_bedit(&mut app, insert);
    let state = app.control_state();
    assert_eq!(
        state["block_editor"]["name"],
        json!("BEDIT_STATE"),
        "{state}"
    );
    assert_eq!(
        state["block_editor"]["handle"],
        json!(format!("{:X}", record_handle(&app, "BEDIT_STATE").value())),
        "{state}"
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
    assert_eq!(app.control_state()["block_editor"], json!(null));
}
