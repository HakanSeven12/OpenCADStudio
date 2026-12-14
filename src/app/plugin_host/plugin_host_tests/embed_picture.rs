use super::*;
use ocs_plugin_api::host::SolidOperation;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

fn new_drawing_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app
}

fn ole_frame(
    app: &OpenCADStudio,
    tab: usize,
    handle: Handle,
) -> Option<&document::entities::Ole2Frame> {
    match app.tabs[tab].scene.session.document.get_entity(handle)? {
        EntityType::Ole2Frame(frame) => Some(frame),
        _ => None,
    }
}

fn temp_file(tag: &str, ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "ocs_plugin_embed_pic_{tag}_{}.{ext}",
        std::process::id()
    ))
}

fn drain_embed_tasks(app: &mut OpenCADStudio) {
    let task = app.take_plugin_embed_picture_tasks();
    app.drive_headless_task(task)
        .expect("plugin embed picture background task");
}

#[test]
fn placeholder_is_returned_immediately_and_filled_by_worker_with_single_undo() {
    let png = temp_file("immediate", "png");
    image::RgbImage::from_pixel(8, 4, image::Rgb([20, 140, 220]))
        .save(&png)
        .unwrap();

    let mut app = new_drawing_app();
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: png.to_string_lossy().into_owned(),
            origin: [1.0, 2.0, 3.0],
            width: 16.0,
            layer: Some("PICTURES".to_string()),
        })
        .expect("placeholder creation succeeds")
    };
    app.finish_pending_history(0);

    // Before the worker runs: placeholder exists with square bounds and no storage.
    let placeholder = ole_frame(&app, 0, handle).expect("placeholder exists");
    assert_eq!(placeholder.common.layer, "PICTURES");
    assert!((placeholder.upper_left_corner.x - 1.0).abs() < 1e-9);
    assert!((placeholder.upper_left_corner.y - 18.0).abs() < 1e-9);
    assert!((placeholder.lower_right_corner.x - 17.0).abs() < 1e-9);
    assert!((placeholder.lower_right_corner.y - 2.0).abs() < 1e-9);
    assert!(
        document::entities::extract_presentation(&placeholder.encoded_payload()).is_none(),
        "placeholder should have no presentation before worker finishes"
    );

    // Run worker and deliver completion.
    drain_embed_tasks(&mut app);

    let filled = ole_frame(&app, 0, handle).expect("filled frame exists");
    assert_eq!(filled.common.layer, "PICTURES");
    assert!((filled.upper_left_corner.x - 1.0).abs() < 1e-9);
    assert!(
        (filled.upper_left_corner.y - 10.0).abs() < 1e-9,
        "height 8 keeps 2:1 aspect"
    );
    assert!((filled.lower_right_corner.x - 17.0).abs() < 1e-9);
    assert!((filled.lower_right_corner.y - 2.0).abs() < 1e-9);
    let raster = match document::entities::extract_presentation(&filled.encoded_payload()) {
        Some(document::entities::OlePresentation::Raster(bytes)) => bytes,
        other => panic!("expected embedded raster, got {other:?}"),
    };
    assert_eq!(raster, std::fs::read(&png).unwrap());
    assert!(
        app.tabs[0].scene.models.images.contains_key(&handle),
        "scene image cache should be populated"
    );

    // Undo removes the frame in one step; Redo restores the filled frame.
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    assert!(
        app.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle)
            .is_none()
    );
    app.redo_steps(1);
    let redone = ole_frame(&app, 0, handle).expect("redone frame exists");
    assert!(
        document::entities::extract_presentation(&redone.encoded_payload()).is_some(),
        "redo must restore the filled frame"
    );

    let _ = std::fs::remove_file(&png);
}

#[test]
fn picture_is_read_and_decoded_on_worker_thread_not_ui_thread() {
    static CALLED_ON_SYNC: AtomicBool = AtomicBool::new(false);
    static WORKER_THREAD_ID: OnceLock<Mutex<Option<std::thread::ThreadId>>> = OnceLock::new();
    static UI_THREAD_ID: OnceLock<std::thread::ThreadId> = OnceLock::new();

    fn test_reader(_path: &str) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
        let current = std::thread::current().id();
        if UI_THREAD_ID.get().copied() == Some(current) {
            CALLED_ON_SYNC.store(true, Ordering::SeqCst);
        }
        *WORKER_THREAD_ID
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap() = Some(current);
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 2, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        Ok(crate::io::ole_embed::EmbeddedImage {
            bytes: png.into_inner(),
            pixel_width: 4,
            pixel_height: 2,
            name: "worker.png".into(),
            source: None,
        })
    }

    let _ = UI_THREAD_ID.set(std::thread::current().id());
    CALLED_ON_SYNC.store(false, Ordering::SeqCst);

    let mut app = new_drawing_app();
    app.plugins.embed_picture_reader = test_reader;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: "virtual.png".into(),
            origin: [0.0, 0.0, 0.0],
            width: 10.0,
            layer: None,
        })
        .expect("placeholder created")
    };
    assert!(
        !CALLED_ON_SYNC.load(Ordering::SeqCst),
        "reader must not run synchronously inside solid_operation"
    );

    drain_embed_tasks(&mut app);

    let recorded_worker = *WORKER_THREAD_ID.get().unwrap().lock().unwrap();
    assert_ne!(
        recorded_worker,
        Some(std::thread::current().id()),
        "reader must execute on a worker thread distinct from the UI thread"
    );
    assert!(!CALLED_ON_SYNC.load(Ordering::SeqCst));
    assert!(
        document::entities::extract_presentation(
            &ole_frame(&app, 0, handle).unwrap().encoded_payload()
        )
        .is_some()
    );
}

#[test]
fn format_rules_preserve_png_jpeg_and_reencode_tiff_as_png() {
    let png = temp_file("fmt", "png");
    let jpg = temp_file("fmt", "jpg");
    let tif = temp_file("fmt", "tif");
    let pic = image::RgbImage::from_pixel(6, 3, image::Rgb([180, 60, 40]));
    pic.save(&png).unwrap();
    pic.save(&jpg).unwrap();
    pic.save(&tif).unwrap();

    let mut app = new_drawing_app();
    let handles: Vec<Handle> = [&png, &jpg, &tif]
        .iter()
        .map(|path| {
            let mut host = HostSession::new(&mut app, 0);
            host.solid_operation(SolidOperation::EmbedPicture {
                path: path.to_string_lossy().into_owned(),
                origin: [0.0, 0.0, 0.0],
                width: 12.0,
                layer: None,
            })
            .unwrap()
        })
        .collect();

    drain_embed_tasks(&mut app);

    let extract = |h: Handle| -> Vec<u8> {
        match document::entities::extract_presentation(
            &ole_frame(&app, 0, h).unwrap().encoded_payload(),
        ) {
            Some(document::entities::OlePresentation::Raster(bytes)) => bytes,
            other => panic!("expected raster, got {other:?}"),
        }
    };
    assert_eq!(extract(handles[0]), std::fs::read(&png).unwrap());
    assert_eq!(extract(handles[1]), std::fs::read(&jpg).unwrap());
    assert_eq!(&extract(handles[2])[..4], b"\x89PNG");

    for f in [&png, &jpg, &tif] {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn missing_or_invalid_picture_reports_error_and_leaves_empty_placeholder() {
    let missing = temp_file("missing", "png");
    let bad = temp_file("bad", "txt");
    std::fs::write(&bad, "not an image").unwrap();

    let mut app = new_drawing_app();
    let h_missing = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: missing.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 5.0,
            layer: None,
        })
        .unwrap()
    };
    app.finish_pending_history(0);
    drain_embed_tasks(&mut app);

    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(last.contains("cannot read the picture"), "got: {last}");
    let placeholder = ole_frame(&app, 0, h_missing).expect("placeholder stays");
    assert!(document::entities::extract_presentation(&placeholder.encoded_payload()).is_none());

    app.undo_steps(1);
    assert!(
        app.tabs[0]
            .scene
            .session
            .document
            .get_entity(h_missing)
            .is_none()
    );
    app.redo_steps(1);
    assert!(ole_frame(&app, 0, h_missing).is_some());

    let h_bad = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: bad.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 5.0,
            layer: None,
        })
        .unwrap()
    };
    drain_embed_tasks(&mut app);
    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(last.contains("cannot read the picture"), "got: {last}");
    assert!(
        document::entities::extract_presentation(
            &ole_frame(&app, 0, h_bad).unwrap().encoded_payload()
        )
        .is_none()
    );

    let _ = std::fs::remove_file(&bad);
}

#[test]
fn reader_panic_is_reported_and_leaves_empty_placeholder() {
    fn panicking_reader(_: &str) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
        panic!("a decoder bug");
    }

    let mut app = new_drawing_app();
    app.plugins.embed_picture_reader = panicking_reader;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: "panics.png".into(),
            origin: [0.0, 0.0, 0.0],
            width: 4.0,
            layer: None,
        })
        .unwrap()
    };

    drain_embed_tasks(&mut app);

    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(
        last.contains("Embed picture failed: a decoder bug"),
        "got: {last}"
    );
    let frame = ole_frame(&app, 0, handle).expect("placeholder intact");
    assert!(document::entities::extract_presentation(&frame.encoded_payload()).is_none());
}

#[test]
fn closed_or_replaced_drawing_drops_worker_result_safely() {
    let png = temp_file("replaced", "png");
    image::RgbImage::from_pixel(4, 2, image::Rgb([10, 20, 30]))
        .save(&png)
        .unwrap();

    // Replaced drawing (document_generation bumped).
    let mut app = new_drawing_app();
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: png.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 8.0,
            layer: None,
        })
        .unwrap()
    };
    let err_rev = app.command_line.error_revision;
    let history_len = app.command_line.history.len();
    app.tabs[0].document_generation += 1;
    drain_embed_tasks(&mut app);
    assert_eq!(app.command_line.error_revision, err_rev, "no error pushed");
    assert_eq!(
        app.command_line.history.len(),
        history_len,
        "no command-line notice pushed"
    );
    assert!(
        document::entities::extract_presentation(
            &ole_frame(&app, 0, handle).unwrap().encoded_payload()
        )
        .is_none()
    );

    // Closed tab.
    let mut app2 = new_drawing_app();
    let _ = app2.update(crate::app::Message::Tab(crate::ui::messages::TabMsg::New));
    assert!(app2.tabs.len() >= 2, "expected a second tab");
    let target_tab = app2.active_tab;
    app2.tabs[target_tab].is_start = false;
    {
        let mut host = HostSession::new(&mut app2, target_tab);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: png.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 8.0,
            layer: None,
        })
        .unwrap();
    }
    let err_rev2 = app2.command_line.error_revision;
    let history_len2 = app2.command_line.history.len();
    let task = app2.take_plugin_embed_picture_tasks();
    app2.tabs.remove(target_tab);
    app2.active_tab = 0;
    app2.drive_headless_task(task).unwrap();
    assert_eq!(
        app2.command_line.error_revision, err_rev2,
        "no error pushed"
    );
    assert_eq!(
        app2.command_line.history.len(),
        history_len2,
        "no command-line notice pushed"
    );

    let _ = std::fs::remove_file(&png);
}

#[test]
fn erased_or_undone_placeholder_ignores_worker_result_safely() {
    let png = temp_file("erased", "png");
    image::RgbImage::from_pixel(4, 2, image::Rgb([10, 20, 30]))
        .save(&png)
        .unwrap();

    // Erased before worker completes (valid file).
    let mut app = new_drawing_app();
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: png.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 8.0,
            layer: None,
        })
        .unwrap()
    };
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.remove_entity(handle));
    }
    let err_rev = app.command_line.error_revision;
    drain_embed_tasks(&mut app);
    assert!(
        app.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle)
            .is_none()
    );
    assert_eq!(app.command_line.error_revision, err_rev);

    // Undone before worker completes (missing file — must not push spurious error).
    let missing = temp_file("erased_missing", "png");
    let mut app2 = new_drawing_app();
    let handle2 = {
        let mut host = HostSession::new(&mut app2, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: missing.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 8.0,
            layer: None,
        })
        .unwrap()
    };
    app2.undo_steps(1);
    assert!(
        app2.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle2)
            .is_none()
    );
    let err_rev2 = app2.command_line.error_revision;
    drain_embed_tasks(&mut app2);
    assert!(
        app2.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle2)
            .is_none()
    );
    assert_eq!(app2.command_line.error_revision, err_rev2);

    let _ = std::fs::remove_file(&png);
}

#[test]
fn edited_placeholder_corners_are_preserved_when_worker_fills_picture() {
    let png = temp_file("edited_corners", "png");
    image::RgbImage::from_pixel(8, 4, image::Rgb([50, 150, 250]))
        .save(&png)
        .unwrap();

    let mut app = new_drawing_app();
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        host.solid_operation(SolidOperation::EmbedPicture {
            path: png.to_string_lossy().into_owned(),
            origin: [0.0, 0.0, 0.0],
            width: 10.0,
            layer: None,
        })
        .unwrap()
    };
    app.finish_pending_history(0);

    // User/plugin resizes the placeholder before the worker finishes.
    {
        let mut host = HostSession::new(&mut app, 0);
        host.push_undo("Resize placeholder");
        let mut edited = match host.document().get_entity(handle).unwrap().clone() {
            EntityType::Ole2Frame(frame) => frame,
            _ => unreachable!(),
        };
        edited.upper_left_corner = document::types::Vector3::new(5.0, 25.0, 0.0);
        edited.lower_right_corner = document::types::Vector3::new(35.0, 5.0, 0.0);
        assert!(host.update_entity(EntityType::Ole2Frame(edited)));
    }
    app.finish_pending_history(0);

    drain_embed_tasks(&mut app);

    let filled = ole_frame(&app, 0, handle).expect("frame exists");
    assert!((filled.upper_left_corner.x - 5.0).abs() < 1e-9);
    assert!((filled.upper_left_corner.y - 25.0).abs() < 1e-9);
    assert!((filled.lower_right_corner.x - 35.0).abs() < 1e-9);
    assert!((filled.lower_right_corner.y - 5.0).abs() < 1e-9);
    assert!(document::entities::extract_presentation(&filled.encoded_payload()).is_some());

    // Undo steps cleanly: filled -> resized placeholder -> initial placeholder -> gone.
    app.undo_steps(1);
    let after_undo1 = ole_frame(&app, 0, handle).unwrap();
    assert!((after_undo1.upper_left_corner.x - 5.0).abs() < 1e-9);
    assert!(document::entities::extract_presentation(&after_undo1.encoded_payload()).is_none());

    app.undo_steps(1);
    let after_undo2 = ole_frame(&app, 0, handle).unwrap();
    assert!((after_undo2.upper_left_corner.x - 0.0).abs() < 1e-9);

    app.undo_steps(1);
    assert!(
        app.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle)
            .is_none()
    );

    let _ = std::fs::remove_file(&png);
}

#[test]
fn synchronous_validation_refusals_create_no_placeholder_or_task() {
    let mut app = new_drawing_app();
    let undo_before = app.tabs[0].history.undo_stack.len();

    for (origin, width, layer, expected_err) in [
        ([f64::NAN, 0.0, 0.0], 10.0, None, "must be finite"),
        (
            [0.0, 0.0, 0.0],
            0.0,
            None,
            "must be finite and greater than zero",
        ),
        (
            [0.0, 0.0, 0.0],
            -5.0,
            None,
            "must be finite and greater than zero",
        ),
        (
            [0.0, 0.0, 0.0],
            10.0,
            Some("  ".to_string()),
            "layer name is empty",
        ),
    ] {
        let err = {
            let mut host = HostSession::new(&mut app, 0);
            host.solid_operation(SolidOperation::EmbedPicture {
                path: "x.png".into(),
                origin,
                width,
                layer,
            })
            .unwrap_err()
        };
        assert!(err.contains(expected_err), "got: {err}");
    }

    assert!(app.plugins.pending_embed_pictures.is_empty());
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before);
    assert_eq!(
        app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Ole2Frame(_)))
            .count(),
        0
    );
}
