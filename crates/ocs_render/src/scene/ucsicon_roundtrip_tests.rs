//! UCSICON (on + at origin = 3) is stored on the model-space `*Active` VPORT;
//! it must survive a save through the scene, in both DWG and DXF.

use std::io::Cursor;

use document::Document;

use crate::scene::Scene;

fn active_bits(doc: &Document) -> Vec<(bool, bool)> {
    doc.vports
        .iter()
        .filter(|v| v.name.trim_start_matches('*').eq_ignore_ascii_case("active"))
        .map(|v| (v.ucsicon_lower, v.ucsicon_origin))
        .collect()
}

#[test]
fn ucsicon_on_and_at_origin_survives_save_in_dwg_and_dxf() {
    let mut scene = Scene::new();
    scene.session.document = Document::new();
    scene.session.current_layout = "Model".to_string();
    scene.sync_camera_to_document();
    let saved = scene.session.document.clone();
    assert_eq!(active_bits(&saved), vec![(true, true)], "after scene save");

    let dwg = document::DwgReader::from_stream(Cursor::new(
        document::DwgWriter::write_to_vec(&saved).unwrap(),
    ))
    .read()
    .unwrap();
    assert_eq!(active_bits(&dwg), vec![(true, true)], "after DWG round trip");

    let dxf_bytes = document::DxfWriter::new(&saved).write_to_vec().unwrap();
    let dxf = document::DxfReader::from_reader(Cursor::new(dxf_bytes.clone()))
        .unwrap()
        .read()
        .unwrap();
    assert_eq!(active_bits(&dxf), vec![(true, true)], "after DXF round trip");

    // The *Active VPORT record in the DXF text carries group 74 = 3.
    let text = String::from_utf8_lossy(&dxf_bytes).replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let start = lines
        .windows(2)
        .position(|w| w[0] == "2" && w[1] == "*Active")
        .expect("*Active VPORT in DXF");
    let mut value = None;
    let mut i = start;
    while i + 1 < lines.len() && lines[i] != "0" {
        if lines[i] == "74" {
            value = Some(lines[i + 1].to_string());
        }
        i += 2;
    }
    assert_eq!(value.as_deref(), Some("3"), "group 74 of *Active");
}
