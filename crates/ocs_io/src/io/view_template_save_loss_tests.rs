//! The view-template save warning against the DWG/DXF writer itself: it is
//! given for the targets that lose the templates, and for no other.
use super::{
    dropped_by_type, dropped_on_save, load_bytes, load_file, save_as_version, save_to_bytes,
    set_dxf_save_options, view_templates_loss, view_templates_lost_in_r12_dxf, DxfSaveOptions,
};
use document::{Document, DxfVersion};
use ocs_session::view_templates::{has_templates, store, ViewTemplate};

fn with_template() -> Document {
    let mut doc = Document::new();
    store(
        &mut doc,
        &[ViewTemplate {
            id: 7,
            name: "Plan".into(),
            ..Default::default()
        }],
    );
    doc
}

fn warned(doc: &Document, version: DxfVersion, is_dxf: bool) -> bool {
    dropped_by_type(&dropped_on_save(doc, version, is_dxf)).contains(&view_templates_loss())
}

#[test]
fn the_warning_matches_what_the_writer_keeps() {
    use DxfVersion::*;
    let doc = with_template();
    for ext in ["dwg", "dxf"] {
        for version in [
            AC1009, AC1012, AC1014, AC1015, AC1018, AC1021, AC1024, AC1027, AC1032,
        ] {
            let bytes = save_to_bytes(&doc, ext, version).unwrap();
            let read = load_bytes(&format!("plan.{ext}"), bytes).unwrap();
            assert_eq!(
                warned(&doc, version, ext == "dxf"),
                !has_templates(&read),
                "{ext} {version:?}"
            );
        }
    }
}

/// Nothing else is lost when an R12 drawing is saved as R12 again, so that
/// save has no other warning to carry this one.
#[test]
fn templates_made_in_an_r12_drawing_are_lost_too() {
    let mut doc = with_template();
    doc.version = DxfVersion::AC1009;
    doc.dwg_source_version = Some(DxfVersion::AC1009);
    assert_eq!(
        dropped_by_type(&dropped_on_save(&doc, DxfVersion::AC1009, false)),
        [view_templates_loss()]
    );
}

#[test]
fn no_warning_without_templates() {
    let doc = Document::new();
    assert!(!warned(&doc, DxfVersion::AC1009, false));
}

#[test]
fn a_dxf_loses_them_only_when_the_options_ask_for_r12() {
    let dir = std::env::temp_dir().join(format!("ocs_view_template_loss_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = with_template();
    for (name, version) in [
        ("r12.dxf", Some(DxfVersion::AC1009)),
        ("r2000.dxf", Some(DxfVersion::AC1015)),
        ("plain.dxf", None),
    ] {
        let path = dir.join(name);
        set_dxf_save_options(
            &path,
            DxfSaveOptions {
                version,
                ..Default::default()
            },
        );
        let warning = view_templates_lost_in_r12_dxf(&doc, &path);
        assert!(
            view_templates_lost_in_r12_dxf(&Document::new(), &path).is_none(),
            "{name}"
        );
        assert!(
            view_templates_lost_in_r12_dxf(&doc, &dir.join("other.dxf")).is_none(),
            "{name}"
        );
        save_as_version(&doc, &path, version.unwrap_or(DxfVersion::AC1009)).unwrap();
        let kept = has_templates(&load_file(&path).unwrap());
        assert_eq!(warning.is_some(), !kept, "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
