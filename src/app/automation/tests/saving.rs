//! Verified saves and the raw file audit.

use super::*;

#[test]
fn audit_rejects_an_undeclared_entity_layer() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#)["ok"],
        true
    );
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session.document
        .entities_mut()
        .next()
        .expect("line")
        .common_mut()
        .layer = "NOT_DECLARED".into();
    let audit =
        app.automation_op(r#"{"op":"audit","target_format":"dwg","target_version":"R14"}"#);
    assert_eq!(audit["ok"], false, "{audit}");
    assert_eq!(audit["issues"][0]["code"], "undeclared_layer", "{audit}");
}

#[test]
fn save_verified_writes_reopens_hashes_and_matches_manifest() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#)["ok"],
        true
    );
    let path = std::env::temp_dir().join(format!(
        "ocs_verified_save_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let _ = std::fs::remove_file(&path);
    let result = app
        .save_verified_request(&serde_json::json!({
            "path":path,
            "target_format":"dwg",
            "target_version":"R14",
            "overwrite":true,
        }))
        .expect("verified save");
    assert_eq!(result["verified"], true, "{result}");
    assert_eq!(result["target_version"], "AC1014", "{result}");
    assert_eq!(result["manifest"]["total"], 1, "{result}");
    assert_eq!(result["sha256"].as_str().map(str::len), Some(64));
    assert!(path.is_file());
    let _ = std::fs::remove_file(path);
}

#[test]
fn manifest_ignores_dimension_display_members_but_keeps_named_block_members() {
    use document::entities::{Dimension, DimensionLinear, Line};
    use document::tables::BlockRecord;
    use document::types::Vector3;
    use document::{Document, EntityType};

    let mut document = Document::new();
    let mut detail = BlockRecord::new("DETAIL");
    detail.handle = document.allocate_handle();
    let detail_handle = detail.handle;
    document.block_records.add(detail).unwrap();
    let mut detail_line =
        Line::from_points(Vector3::new(20.0, 0.0, 0.0), Vector3::new(30.0, 0.0, 0.0));
    detail_line.common.owner_handle = detail_handle;
    document.add_entity(EntityType::Line(detail_line)).unwrap();

    let mut dimension =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
    dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    document
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
            dimension,
        ))))
        .unwrap();
    crate::modules::draw::modify::explode::bake_dimension_blocks(&mut document);

    let manifest = super::super::verify::document_manifest(&document);
    assert_eq!(manifest["total"], 2, "{manifest}");
    assert_eq!(manifest["by_type"]["Dimension"], 1, "{manifest}");
    assert_eq!(manifest["by_type"]["Line"], 1, "{manifest}");
}

#[test]
fn save_verified_dimension_round_trip_ignores_generated_display_block() {
    use document::entities::{Dimension, DimensionLinear, EntityType};
    use document::types::Vector3;

    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut dimension =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
    dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    app.tabs[app.active_tab]
        .scene
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
            dimension,
        ))));
    let path = std::env::temp_dir().join(format!(
        "ocs_verified_dimension_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let _ = std::fs::remove_file(&path);
    let result = app
        .save_verified_request(&serde_json::json!({
            "path":path,
            "target_format":"dwg",
            "target_version":"R14",
            "overwrite":true,
        }))
        .expect("dimension save_verified");
    assert_eq!(result["verified"], true, "{result}");
    assert_eq!(result["manifest"]["total"], 1, "{result}");
    assert_eq!(result["manifest"]["by_type"]["Dimension"], 1, "{result}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn save_verified_refreshes_current_disk_fingerprint_for_follow_up_save() {
    use document::entities::{Dimension, DimensionLinear, EntityType};
    use document::types::Vector3;

    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut dimension =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
    dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
            dimension,
        ))));
    let path = std::env::temp_dir().join(format!(
        "ocs_verified_dimension_follow_up_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let _ = std::fs::remove_file(&path);
    let version = app.tabs[i].scene.session.document.version;
    app.save_tab_synchronously_protected_as(i, path.clone(), version, true, false)
        .expect("initial protected save");

    let result = app
        .save_verified_request(&serde_json::json!({
            "path":path,
            "target_format":"dwg",
            "target_version":"R14",
            "overwrite":true,
        }))
        .expect("dimension save_verified");
    assert_eq!(result["verified"], true, "{result}");
    let captured = crate::io::edit_lock::FileFingerprint::capture(&path).unwrap();
    assert_eq!(app.tabs[i].disk_fingerprint.as_ref(), Some(&captured));

    let ordinary =
        app.automation_op(&serde_json::json!({"op":"save", "path":path}).to_string());
    assert_eq!(ordinary["ok"], true, "{ordinary}");
    assert!(
        !ordinary["error"]
            .as_str()
            .unwrap_or_default()
            .contains("changed outside")
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn save_verified_accepts_new_dimension_with_baked_block() {
    use document::entities::{Dimension, DimensionLinear};
    use document::{EntityType, Vector3};

    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    let path = std::env::temp_dir().join(format!(
        "ocs_verified_dim_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let _ = std::fs::remove_file(&path);
    let result = app
        .save_verified_request(&serde_json::json!({
            "path":path,
            "target_format":"dwg",
            "overwrite":true,
        }))
        .expect("verified save of a new dimension");
    assert_eq!(result["verified"], true, "{result}");
    assert!(path.is_file());
    let _ = std::fs::remove_file(path);
}

#[test]
fn explicit_target_version_parser_never_silently_defaults() {
    assert_eq!(
        crate::io::parse_target_version("R14").unwrap(),
        document::DxfVersion::AC1014
    );
    assert_eq!(
        crate::io::parse_target_version("AC1015").unwrap(),
        document::DxfVersion::AC1015
    );
    assert!(crate::io::parse_target_version("R12").is_err());
    assert!(crate::io::parse_target_version("future").is_err());
}

#[test]
fn raw_dxf_audit_detects_dangling_handle_references() {
    let path =
        std::env::temp_dir().join(format!("ocs_dangling_handle_{}.dxf", std::process::id()));
    std::fs::write(&path, "  0\nLINE\n  5\n1\n330\n2\n").unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(audit["ok"], false, "{audit}");
    assert_eq!(audit["dangling_handles"], serde_json::json!(["2"]));
    let _ = std::fs::remove_file(path);
}

/// A reactor naming an object that is gone (as drawings from other CAD
/// carry) is reported, but the file is sound; an owner that is gone is not.
#[test]
fn raw_dxf_audit_reports_dangling_reactors_without_failing() {
    let path =
        std::env::temp_dir().join(format!("ocs_dangling_reactor_{}.dxf", std::process::id()));
    std::fs::write(
        &path,
        "  0
LINE
  5
1
102
{ACAD_REACTORS
330
DEAD
102
}
330
1
",
    )
    .unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(audit["ok"], true, "{audit}");
    assert_eq!(audit["dangling_reactors"], serde_json::json!(["DEAD"]));
    assert_eq!(audit["dangling_handles"], serde_json::json!([]));
    let _ = std::fs::remove_file(path);
}

/// The same through save_verified: a line whose reactor names a missing
/// object saves as DXF, as it already did as DWG.
#[test]
fn save_verified_dxf_tolerates_a_dangling_entity_reactor() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    {
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let handle = document.entities().next().unwrap().common().handle;
        document
            .get_entity_mut(handle)
            .unwrap()
            .common_mut()
            .reactors
            .push(document::Handle::new(0xDEAD0));
    }
    for format in ["dwg", "dxf"] {
        let path = std::env::temp_dir().join(format!(
            "ocs_dangling_reactor_save_{}.{format}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let result = app
            .save_verified_request(&serde_json::json!({
                "path":path,"target_format":format,"target_version":"AC1027","overwrite":true,
            }))
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(result["verified"], true, "{format}: {result}");
        let _ = std::fs::remove_file(path);
    }
}

/// SORTENTSTABLE keeps its sort handles under code 5 after its own; they
/// are not declared handles (#2211). A record's second own handle still is.
#[test]
fn raw_dxf_audit_counts_only_a_records_own_handle() {
    let path = std::env::temp_dir().join(format!("ocs_sortents_{}.dxf", std::process::id()));
    std::fs::write(
        &path,
        "  0\nTEXT\n  5\n2F\n  0\nTEXT\n  5\n30\n  0\nSORTENTSTABLE\n  5\n33\n331\n2F\n  5\n30\n331\n30\n  5\n2F\n",
    )
    .unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(audit["duplicate_handles"], serde_json::json!([]), "{audit}");
    std::fs::write(&path, "  0\nTEXT\n  5\n2F\n  0\nLINE\n  5\n2F\n").unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(
        audit["duplicate_handles"],
        serde_json::json!(["2F"]),
        "{audit}"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn raw_dxf_audit_marks_binary_input_as_skipped() {
    let path = std::env::temp_dir().join(format!("ocs_binary_dxf_{}.dxf", std::process::id()));
    std::fs::write(&path, b"AutoCAD Binary DXF\r\n\x1a\0").unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(audit["ok"], true, "{audit}");
    assert_eq!(audit["skipped"], "binary_dxf", "{audit}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn raw_dxf_audit_detects_objects_orphaned_from_the_root_dictionary() {
    let path =
        std::env::temp_dir().join(format!("ocs_orphaned_object_{}.dxf", std::process::id()));
    std::fs::write(
        &path,
        "0\nSECTION\n2\nOBJECTS\n0\nDICTIONARY\n5\nC\n330\n0\n0\nDICTIONARY\n5\n23\n330\nC\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    let audit = super::super::verify::audit_ascii_dxf_references(&path).unwrap();
    assert_eq!(audit["ok"], false, "{audit}");
    assert_eq!(audit["orphaned_objects"], serde_json::json!(["23"]));
    let _ = std::fs::remove_file(path);
}
