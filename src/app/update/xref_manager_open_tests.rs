//! Open in the External References list: a drawing can name any file as its
//! image, so a program must not be started.

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::xref_manager::{XrefMsg, XrefPaletteOp, XrefRowId};

/// What the command line says after Open on an image that is the file `name`
/// beside the drawing.
fn open_image(folder: &std::path::Path, name: &str) -> String {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(folder.join("host.dwg"));
    let doc = &mut app.tabs[i].scene.session.document;
    let handle = doc.allocate_handle();
    let mut image = document::objects::ImageDefinition::with_dimensions(name.to_string(), 8, 8);
    image.handle = handle;
    doc.objects.insert(
        handle,
        document::objects::ObjectType::ImageDefinition(image),
    );
    app.refresh_xref_manager();
    let entry = &app.xref_ui.xref_manager.entries[0];
    assert!(entry.found_at.is_some(), "{name} is on disk");
    let row = XrefRowId::of(entry.key, &entry.saved_path);
    let _ = app.update(Message::Xref(XrefMsg::RowOp(row, XrefPaletteOp::Open)));
    app.command_line.history.last().unwrap().text.clone()
}

#[test]
fn open_refuses_a_file_that_is_no_reference() {
    let folder = tempfile::tempdir().unwrap();
    // The last one has no extension, as programs on macOS and Linux.
    for name in [
        "photo.command",
        "photo.png.exe",
        "photo.BAT",
        "photo.desktop",
        "photo",
    ] {
        std::fs::write(folder.path().join(name), b"").unwrap();
        let said = open_image(folder.path(), name);
        assert!(said.contains("is not opened"), "{name}: {said}");
    }
}

#[test]
fn open_still_opens_images_and_documents() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["photo.PNG", "plan.pdf", "site.dgn", "scan.rcp", "flight.LAS"] {
        std::fs::write(folder.path().join(name), b"").unwrap();
        let said = open_image(folder.path(), name);
        assert!(said.contains("opening"), "{name}: {said}");
    }
}

#[cfg(unix)]
#[test]
fn open_refuses_a_link_with_an_image_name_to_a_program() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("run.command"), b"").unwrap();
    std::os::unix::fs::symlink("run.command", folder.path().join("photo.png")).unwrap();
    let said = open_image(folder.path(), "photo.png");
    assert!(said.contains("is not opened"), "{said}");
}
