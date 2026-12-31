//! Transactions and checkpoints.

use super::*;

#[test]
fn held_transaction_commits_as_one_undo_step_and_rolls_back() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let point = |request_id: &str, x: i32| {
        format!(
            r#"{{"protocol":1,"op":"entities_create","request_id":"{request_id}","document_id":{{doc}},"client_id":"tx-client","entities":[{{"type":"Point","location":[{x},0]}}]}}"#
        )
    };
    let began = mutate(
        &mut app,
        r#"{"protocol":1,"op":"tx_begin","request_id":"tx-a","document_id":{doc},"client_id":"tx-client","label":"Two points"}"#,
    );
    assert_eq!(began["ok"], true, "{began}");
    assert_eq!(began["result"]["tx_id"], "tx-a");

    let busy = mutate(
        &mut app,
        r#"{"protocol":1,"op":"tx_begin","request_id":"tx-b","document_id":{doc},"client_id":"other-client"}"#,
    );
    assert_eq!(busy["code"], "transaction_busy", "{busy}");

    for (request_id, x) in [("p1", 0), ("p2", 10)] {
        let created = mutate(&mut app, &point(request_id, x));
        assert_eq!(created["ok"], true, "{created}");
    }
    assert_eq!(count_type(&mut app, "Point"), 2);

    let listed = app.automation_op(r#"{"protocol":1,"op":"checkpoint_list"}"#);
    assert_eq!(listed["transaction"]["tx_id"], "tx-a", "{listed}");

    let committed = mutate(
        &mut app,
        r#"{"protocol":1,"op":"tx_commit","request_id":"tx-a-commit","document_id":{doc},"client_id":"tx-client","tx_id":"tx-a"}"#,
    );
    assert_eq!(committed["result"]["entries"], 1, "{committed}");

    // One undo takes both points back; redo brings both.
    let undone = mutate(
        &mut app,
        r#"{"protocol":1,"op":"undo","request_id":"u1","document_id":{doc},"client_id":"tx-client"}"#,
    );
    assert_eq!(undone["ok"], true, "{undone}");
    assert_eq!(count_type(&mut app, "Point"), 0);
    let redone = mutate(
        &mut app,
        r#"{"protocol":1,"op":"redo","request_id":"r1","document_id":{doc},"client_id":"tx-client"}"#,
    );
    assert_eq!(redone["ok"], true, "{redone}");
    assert_eq!(count_type(&mut app, "Point"), 2);

    // Rollback leaves no trace and restores the undo depth.
    let depth_before = app.tabs[app.active_tab].history.undo_stack.len();
    let began = mutate(
        &mut app,
        r#"{"protocol":1,"op":"tx_begin","request_id":"tx-c","document_id":{doc},"client_id":"tx-client"}"#,
    );
    assert_eq!(began["ok"], true, "{began}");
    let denied = mutate(
        &mut app,
        r#"{"protocol":1,"op":"undo","request_id":"u2","document_id":{doc},"client_id":"tx-client"}"#,
    );
    assert_eq!(
        denied["code"], "operation_not_allowed_in_transaction",
        "{denied}"
    );
    let created = mutate(&mut app, &point("p3", 20));
    assert_eq!(created["ok"], true, "{created}");
    assert_eq!(count_type(&mut app, "Point"), 3);
    let rolled = mutate(
        &mut app,
        r#"{"protocol":1,"op":"tx_rollback","request_id":"tx-c-rollback","document_id":{doc},"client_id":"tx-client","tx_id":"tx-c"}"#,
    );
    assert_eq!(rolled["result"]["rolled_back"], true, "{rolled}");
    assert_eq!(count_type(&mut app, "Point"), 2);
    assert_eq!(
        app.tabs[app.active_tab].history.undo_stack.len(),
        depth_before
    );
}

#[test]
fn checkpoints_restore_along_the_undo_stream() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let saved = mutate(
        &mut app,
        r#"{"protocol":1,"op":"checkpoint_save","request_id":"cp1","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
    );
    assert_eq!(saved["ok"], true, "{saved}");
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"p1","document_id":{doc},"client_id":"tx-client","entities":[{"type":"Point","location":[0,0]}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    assert_eq!(count_type(&mut app, "Point"), 1);

    let restored = mutate(
        &mut app,
        r#"{"protocol":1,"op":"checkpoint_restore","request_id":"cp2","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
    );
    assert_eq!(restored["result"]["direction"], "undo", "{restored}");
    assert_eq!(count_type(&mut app, "Point"), 0);

    let listed = app.automation_op(r#"{"protocol":1,"op":"checkpoint_list"}"#);
    assert_eq!(listed["checkpoints"][0]["name"], "base", "{listed}");

    let discarded = mutate(
        &mut app,
        r#"{"protocol":1,"op":"checkpoint_discard","request_id":"cp3","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
    );
    assert_eq!(discarded["ok"], true, "{discarded}");
    let missing = mutate(
        &mut app,
        r#"{"protocol":1,"op":"checkpoint_restore","request_id":"cp4","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
    );
    assert_eq!(missing["code"], "checkpoint_not_found", "{missing}");
}
