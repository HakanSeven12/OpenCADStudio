use crate::app::OpenCADStudio;
use document::entities::Line;
use document::EntityType;

/// The clipboard writes a task leaves to the GUI toolkit, which writes
/// text only.
fn toolkit_clipboard_writes(task: iced::Task<crate::app::Message>) -> Vec<String> {
    use iced::futures::StreamExt;
    let mut writes = Vec::new();
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return writes;
    };
    while let Some(action) = iced::futures::executor::block_on(stream.next()) {
        if let iced_runtime::Action::Clipboard(iced_runtime::clipboard::Action::Write {
            content,
            ..
        }) = action
        {
            writes.push(format!("{content:?}"));
        }
    }
    writes
}

#[test]
fn copyclip_does_not_leave_the_svg_to_a_text_only_write() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 40.0, 20.0, 0.0,
        )));
    app.tabs[i].scene.select_entity(line, true);
    let task = app.dispatch_command("COPYCLIP");
    let writes = toolkit_clipboard_writes(task);
    let written = crate::sys::clipboard_svg::test_record::take();
    assert_eq!(written.len(), 1, "one write of the system clipboard");
    let formats: Vec<&str> = written[0]
        .iter()
        .map(|(format, _)| format.as_ref())
        .collect();
    // No text format: text-only programs got the markup (#4974). On
    // Windows the copy also goes on as a drawing (#5387).
    #[cfg(target_os = "windows")]
    assert_eq!(formats, ["image/svg+xml", crate::sys::clipboard_dwg::FORMAT]);
    #[cfg(not(target_os = "windows"))]
    assert_eq!(formats, ["image/svg+xml"]);
    let (_, svg) = written[0]
        .iter()
        .find(|(format, _)| *format == "image/svg+xml")
        .expect("the SVG format");
    let svg = std::str::from_utf8(svg).expect("UTF-8 markup");
    assert!(
        svg.starts_with("<?xml") && svg.contains("<svg"),
        "{svg:.60}"
    );
    assert!(
        writes.is_empty(),
        "the SVG went to the clipboard as text only: {:?}",
        writes
            .iter()
            .map(|write| write.chars().take(60).collect::<String>())
            .collect::<Vec<_>>()
    );
}
