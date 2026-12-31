//! Entity queries.

use super::*;

#[test]
fn query_rejects_a_field_no_matched_entity_carries() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);

    // A requested field has to come back. Answering with the handle alone
    // reads as "this entity has no such value", which is a different claim
    // and the caller cannot tell the two apart.
    let r = app.automation_op(
        r#"{"op":"query","type":"Line","detail":"full","fields":["actual_measurement"]}"#,
    );
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap_or_default()
            .contains("actual_measurement"),
        "{r}"
    );

    // A field the entity does carry still comes through on its own.
    let r =
        app.automation_op(r#"{"op":"query","type":"Line","detail":"full","fields":["layer"]}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["entities"][0].get("layer").is_some(), "{r}");
    assert!(r["entities"][0].get("bounds").is_none(), "{r}");
}

#[test]
fn query_pages_add_up_to_the_whole_answer() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for command in ["LINE 0,0 10,0", "CIRCLE 5,5 2", "LINE 0,9 10,9", "LINE 0,3 10,3"] {
        let _ = app.automation_op(&json!({"op": "run", "cmd": command}).to_string());
    }
    for query in [
        json!({}),
        json!({"near": [5, 4]}),
        json!({"type": "Line"}),
        json!({"where": [{"path": "/type", "op": "eq", "value": "Line"}]}),
        json!({"fields": ["type", "space"]}),
    ] {
        let mut ask = |offset: usize, limit: usize| {
            let mut request = query.clone();
            request["op"] = json!("query");
            request["offset"] = json!(offset);
            request["limit"] = json!(limit);
            app.automation_op(&request.to_string())
        };
        let whole = ask(0, 100);
        let all = whole["entities"].as_array().expect("entities").clone();
        assert!(all.len() >= 3, "{whole}");
        for (offset, entity) in all.iter().enumerate() {
            let page = ask(offset, 1);
            assert_eq!(page["entities"], json!([entity]), "{query} at {offset}");
            assert_eq!(page["count"], all.len());
            let next = (offset + 1 < all.len()).then_some(offset + 1);
            assert_eq!(page["next_offset"], json!(next));
        }
        let past = ask(all.len() + 5, 1);
        assert_eq!(past["entities"], json!([]));
        assert_eq!(past["count"], all.len());
    }

    // Only the circle has a radius; its page is not the one asked for.
    let elsewhere = app.automation_op(r#"{"op":"query","limit":1,"fields":["radius"]}"#);
    let full = app.automation_op(r#"{"op":"query","fields":["radius"]}"#);
    assert_eq!(elsewhere["ok"], full["ok"], "{elsewhere}");
    assert_eq!(elsewhere["error"], full["error"]);
    assert_eq!(elsewhere["entities"][0], full["entities"][0]);
}

#[test]
fn query_where_resolves_summary_and_full_record_paths() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"where-record-paths","document_id":{doc},"entities":[
                {"type":"Line","start":[0,0],"end":[10,0],"color":1},
                {"type":"Solid","corners":[[0,0,0],[2,0,0],[0,2,0]],"color":1},
                {"type":"Solid","corners":[[3,0,0],[5,0,0],[3,2,0]],"color":2}
            ]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");

    for detail in ["summary", "geometry", "full"] {
        let q = app.automation_op(&format!(
            r#"{{"op":"query","type":"Line","detail":"{detail}","where":[{{"path":"/layer","op":"eq","value":"0"}}]}}"#
        ));
        assert_eq!(q["ok"], true, "{q}");
        assert_eq!(q["count"], 1, "{q}");
        assert_eq!(q["entities"][0]["layer"], "0");
    }

    let q = app.automation_op(
        r#"{"op":"query","type":"Solid","detail":"full","where":[{"path":"/properties/common/color/Index","op":"eq","value":1}]}"#,
    );
    assert_eq!(q["ok"], true, "{q}");
    assert_eq!(q["count"], 1, "{q}");
    assert_eq!(
        q["entities"][0]["properties"]["common"]["color"]["Index"],
        1
    );

    let q = app.automation_op(
        r#"{"op":"query","detail":"full","where":[{"path":"/type","op":"eq","value":"Solid"},{"path":"/properties/common/color/Index","op":"eq","value":1}]}"#,
    );
    assert_eq!(q["ok"], true, "{q}");
    assert_eq!(q["count"], 1, "{q}");

    let q = app.automation_op(
        r#"{"op":"query","type":"Solid","detail":"full","where":[{"path":"properties/common/color/Index","op":"eq","value":1}]}"#,
    );
    assert_eq!(q["ok"], false, "{q}");
}

#[test]
fn text_entities_expose_plain_text_and_usable_bounds() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mtext = document::MText::with_value(
        "\\A1;10.5000",
        document::types::Vector3::new(10.0, 20.0, 0.0),
    );
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::MText(Box::new(mtext)));

    let q = app.automation_op(
        r#"{"op":"query","type":"MTEXT","detail":"full","fields":["value","text","height","bounds"]}"#,
    );
    assert_eq!(q["count"], 1);
    assert_eq!(q["entities"][0]["value"], "\\A1;10.5000");
    assert_eq!(q["entities"][0]["text"], "10.5000");
    let min_x = q["entities"][0]["bounds"]["min"][0].as_f64().unwrap();
    let max_x = q["entities"][0]["bounds"]["max"][0].as_f64().unwrap();
    assert!(max_x > min_x, "text bounds must have width");
}

#[test]
fn query_names_the_space_each_entity_is_drawn_in() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(handles.len(), 2, "{q}");
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"sp1","document_id":{{doc}},"name":"SPACE_SRC","base":[0,0,0],"handles":["{}"]}}"#,
            handles[1]
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    let i = app.active_tab;
    let record = |name: &str| {
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.name == name)
            .map(|record| record.handle.value())
            .unwrap_or_else(|| panic!("{name} is not defined"))
    };
    let model_space = record("*Model_Space");
    let definition = record("SPACE_SRC");

    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let entities = q["entities"].as_array().unwrap();
    let in_model = entities
        .iter()
        .find(|entity| entity["space"] == "*Model_Space")
        .unwrap_or_else(|| panic!("the model-space line is missing: {q}"));
    assert_eq!(in_model["handle"], handles[0].as_str(), "{in_model}");
    assert_eq!(in_model["owner"], format!("{model_space:X}"), "{in_model}");
    let in_definition = entities
        .iter()
        .find(|entity| entity["space"] == "SPACE_SRC")
        .unwrap_or_else(|| panic!("the definition's line is missing: {q}"));
    assert_eq!(
        in_definition["owner"],
        format!("{definition:X}"),
        "{in_definition}"
    );
    assert_ne!(
        in_definition["handle"],
        handles[1].as_str(),
        "{in_definition}"
    );
}

#[test]
fn query_reports_the_constraints_that_reference_each_entity() {
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };

    let mut app = super::super::OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,5 10,5"}"#);
    let i = app.active_tab;
    let lines: Vec<document::Handle> = {
        let document = &app.tabs[i].scene.session.document;
        let mut lines: Vec<_> = document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Line(_)))
            .map(|entity| entity.common().handle)
            .collect();
        lines.sort_by_key(|handle| handle.value());
        lines
    };
    let [first, second] = [lines[0], lines[1]];
    {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Parallel,
            vec![ParametricRef::whole(first), ParametricRef::whole(second)],
            None,
        );
        set.add(
            ConstraintKind::Vertical,
            vec![ParametricRef::whole(second)],
            None,
        );
        set.constraints.last_mut().expect("just added").enabled = false;
    }
    let hex = |handle: document::Handle| format!("{:X}", handle.value());
    let parallel = json!([{
        "kind": "Parallel",
        "participants": [hex(first), hex(second)],
        "enabled": true,
        "conflict": null,
        "form": null
    }]);

    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entities = q["entities"].as_array().expect("query entities");
    let find = |handle: document::Handle| {
        entities
            .iter()
            .find(|entity| entity["handle"] == hex(handle).as_str())
            .unwrap_or_else(|| panic!("{} is missing from {q}", hex(handle)))
    };
    assert_eq!(find(first)["constraints"], parallel, "{}", find(first));
    assert_eq!(
        find(second)["constraints"],
        json!([
            {
                "kind": "Parallel",
                "participants": [hex(first), hex(second)],
                "enabled": true,
                "conflict": null,
                "form": null
            },
            {
                "kind": "Vertical",
                "participants": [hex(second)],
                "enabled": false,
                "conflict": null,
                "form": null
            }
        ]),
        "{}",
        find(second)
    );

    // The record stream is the read that found no association at all.
    let records = app.automation_op(r#"{"op":"records","collection":"entities"}"#);
    let records = records["records"].as_array().expect("entity records");
    let record = records
        .iter()
        .find(|record| record["handle"] == hex(first).as_str())
        .unwrap_or_else(|| panic!("{} is missing from the record stream", hex(first)));
    assert_eq!(record["constraints"], parallel, "{record}");

    // Summary detail is identity only; constraints start at geometry.
    let summary = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    for entity in summary["entities"].as_array().expect("summary entities") {
        assert!(entity.get("constraints").is_none(), "{entity}");
    }

    // A constraint naming the same entity twice still reports one
    // participant.
    app.tabs[i]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Coincident,
            vec![ParametricRef::whole(first), ParametricRef::whole(first)],
            None,
        );
    let deduped = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entry = deduped["entities"]
        .as_array()
        .expect("query entities")
        .iter()
        .find(|entity| entity["handle"] == hex(first).as_str())
        .expect("first line");
    assert_eq!(
        entry["constraints"],
        json!([
            {"kind": "Parallel", "participants": [hex(first), hex(second)], "enabled": true, "conflict": null, "form": null},
            {"kind": "Coincident", "participants": [hex(first)], "enabled": true, "conflict": null, "form": null}
        ]),
        "{entry}"
    );
}

/// A flagged constraint is named as such on the entity's constraint
/// records, so the conflict badge has a read path that says which
/// constraint disagrees and how.
#[test]
fn query_names_a_flagged_constraint_and_its_kind() {
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };

    let mut app = super::super::OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,3"}"#);
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find(|entity| matches!(entity, document::EntityType::Line(_)))
        .map(|entity| entity.common().handle)
        .expect("the line");
    {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
    assert_eq!(
        app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map(|set| set.conflicts.len())
            .unwrap_or(0),
        1,
        "the duplicate is flagged"
    );

    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let constraints = q["entities"][0]["constraints"]
        .as_array()
        .expect("constraint records");
    assert_eq!(constraints.len(), 2, "{q}");
    assert!(
        constraints
            .iter()
            .all(|constraint| constraint["kind"] == "Horizontal"),
        "{q}"
    );
    assert_eq!(
        constraints
            .iter()
            .filter(|constraint| constraint["conflict"] == "Redundant")
            .count(),
        1,
        "the flagged duplicate is named, the other stays clear: {q}"
    );
    assert_eq!(
        constraints
            .iter()
            .filter(|constraint| constraint["conflict"].is_null())
            .count(),
        1,
        "{q}"
    );
}
