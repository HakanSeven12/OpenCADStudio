use crate::app::{Message, OpenCADStudio};
use ocs_model::media::image_source::DecodedImage;
use crate::ui::messages::{AttachFileMsg, TabMsg};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

fn new_drawing_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app
}

fn write_png(tag: &str, width: u32, height: u32) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "ocs_image_attach_test_{tag}_{}.png",
        std::process::id()
    ));
    image::RgbImage::from_pixel(width, height, image::Rgb([30, 120, 210]))
        .save(&path)
        .unwrap();
    path
}

fn write_corrupt_png(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "ocs_image_attach_corrupt_{tag}_{}.png",
        std::process::id()
    ));
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let ihdr_data: [u8; 13] = [
        0, 0, 0, 100, // width = 100
        0, 0, 0, 100, // height = 100
        8, 2, 0, 0, 0,
    ];
    let push_chunk = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32_ieee(tag, data);
        out.extend_from_slice(&crc.to_be_bytes());
    };
    push_chunk(&mut bytes, b"IHDR", &ihdr_data);
    push_chunk(&mut bytes, b"IDAT", b"GARBAGE_NOT_ZLIB");
    push_chunk(&mut bytes, b"IEND", &[]);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn write_over_budget_png(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "ocs_image_attach_huge_{tag}_{}.png",
        std::process::id()
    ));
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let w = 25_000u32.to_be_bytes();
    let h = 25_000u32.to_be_bytes();
    let ihdr_data: [u8; 13] = [
        w[0], w[1], w[2], w[3], h[0], h[1], h[2], h[3], 8, 0, 0, 0, 0,
    ];
    let push_chunk = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32_ieee(tag, data);
        out.extend_from_slice(&crc.to_be_bytes());
    };
    push_chunk(&mut bytes, b"IHDR", &ihdr_data);
    push_chunk(&mut bytes, b"IDAT", &[]);
    push_chunk(&mut bytes, b"IEND", &[]);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn crc32_ieee(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn attach_rejects_over_budget_and_corrupt_images_like_imageattach() {
    let corrupt = write_corrupt_png("attach");
    let huge = write_over_budget_png("attach");

    // Corrupt body PNG via ATTACH
    let mut app = new_drawing_app();
    let task = app.update(Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(
        corrupt.clone(),
    ))));
    assert!(app.tabs[0].active_cmd.is_none());
    app.drive_headless_task(task).unwrap();
    assert!(
        app.tabs[0].active_cmd.is_none(),
        "corrupt PNG must not start ImageCommand"
    );
    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(last.contains("IMAGE:"), "got: {last}");

    // Over-budget PNG (>2048 MB) via ATTACH
    let mut app2 = new_drawing_app();
    let task2 = app2.update(Message::AttachFile(AttachFileMsg::AttachPickResult(Ok(
        huge.clone(),
    ))));
    app2.drive_headless_task(task2).unwrap();
    assert!(
        app2.tabs[0].active_cmd.is_none(),
        "over-budget PNG must not start ImageCommand"
    );
    let last2 = app2.command_line.history.last().unwrap().text.clone();
    assert!(last2.contains("IMAGE:"), "got: {last2}");

    let _ = std::fs::remove_file(corrupt);
    let _ = std::fs::remove_file(huge);
}

#[test]
fn image_attach_and_drop_run_on_worker_thread_not_ui_thread() {
    static RAN_SYNC: AtomicBool = AtomicBool::new(false);
    static UI_THREAD: OnceLock<std::thread::ThreadId> = OnceLock::new();
    static WORKER_THREAD: OnceLock<Mutex<Option<std::thread::ThreadId>>> = OnceLock::new();

    fn test_reader(path: std::path::PathBuf) -> Result<(std::path::PathBuf, DecodedImage), String> {
        let cur = std::thread::current().id();
        if UI_THREAD.get().copied() == Some(cur) {
            RAN_SYNC.store(true, Ordering::SeqCst);
        }
        *WORKER_THREAD
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap() = Some(cur);
        let picture = DecodedImage {
            pixels: Default::default(),
            width: 64,
            height: 32,
            source_width: 64,
            source_height: 32,
        };
        Ok((path, picture))
    }

    let _ = UI_THREAD.set(std::thread::current().id());
    RAN_SYNC.store(false, Ordering::SeqCst);

    let mut app = new_drawing_app();
    let task = app.read_image_for_attach_with(std::path::PathBuf::from("aerial.png"), test_reader);
    assert!(
        !RAN_SYNC.load(Ordering::SeqCst),
        "reader must not execute synchronously on UI thread"
    );
    assert!(app.tabs[0].active_cmd.is_none());
    assert!(
        app.script_busy(),
        "script_busy must wait for in-flight image read"
    );

    app.drive_headless_task(task).unwrap();

    assert!(!app.script_busy());
    assert!(!RAN_SYNC.load(Ordering::SeqCst));
    assert_ne!(
        *WORKER_THREAD.get().unwrap().lock().unwrap(),
        Some(std::thread::current().id())
    );
    assert!(app.tabs[0].active_cmd.is_some());
}

#[test]
fn multiline_script_pauses_during_imageattach_and_places_image() {
    let png = write_png("script", 4, 2);
    let mut app = new_drawing_app();
    let script = format!("IMAGEATTACH \"{}\"\n0,0\n5,0\n", png.display());
    let task = app.run_script("inline.scr", &script);
    app.drive_headless_task(task).unwrap();

    assert!(!app.script_busy());
    let image = app.tabs[0]
        .scene
        .session
        .document
        .entities()
        .find_map(|e| match e {
            document::EntityType::RasterImage(img) => Some(img.clone()),
            _ => None,
        })
        .expect("script should place RasterImage after worker completes");
    assert_eq!(image.file_path, png.to_string_lossy());
    let width = image.u_vector.length() * image.size.x;
    assert!((width - 5.0).abs() < 1e-6, "width={width}");

    let _ = std::fs::remove_file(png);
}

/// The image placed draws the pixels the worker unpacked: a file too large for
/// the cache is not unpacked a second time while the window waits.
#[test]
fn the_placed_image_keeps_the_pixels_the_worker_unpacked() {
    let png = write_png("held", 4, 2);
    let mut app = new_drawing_app();
    let task = app.read_image_for_attach(png.clone());
    app.drive_headless_task(task).unwrap();
    // A picture over the budget of the cache is not in it.
    ocs_model::media::image_source::image_cache()
        .lock()
        .unwrap()
        .pop(&png.to_string_lossy().into_owned());
    std::fs::remove_file(&png).unwrap();

    let script = app.run_script("inline.scr", "0,0\n5,0\n");
    app.drive_headless_task(script).unwrap();
    let images = &app.tabs[0].scene.models.images;
    assert_eq!(images.len(), 1, "placed without reading the file again");
}

#[test]
fn image_attach_worker_panic_is_reported_and_clears_script_busy() {
    fn panicking_reader(_: std::path::PathBuf) -> Result<(std::path::PathBuf, DecodedImage), String> {
        panic!("a decoder bug");
    }

    let mut app = new_drawing_app();
    let task =
        app.read_image_for_attach_with(std::path::PathBuf::from("bad.png"), panicking_reader);
    assert!(app.script_busy());
    app.drive_headless_task(task).unwrap();

    assert!(!app.script_busy());
    assert!(app.tabs[0].active_cmd.is_none());
    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(
        last.contains("IMAGEATTACH failed: a decoder bug"),
        "got: {last}"
    );
}

#[test]
fn image_embed_worker_starts_command_and_catches_panics() {
    let png = write_png("embed", 6, 3);
    let mut app = new_drawing_app();
    let task = app.read_embedded_image(png.clone());
    assert!(app.tabs[0].active_cmd.is_none());
    assert!(app.script_busy());
    app.drive_headless_task(task).unwrap();
    assert!(!app.script_busy());
    assert!(app.tabs[0].active_cmd.is_some());
    let last = app.command_line.history.last().unwrap().text.clone();
    assert!(last.contains("Specify insertion point"), "got: {last}");

    fn panicking_embed(_: &std::path::Path) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
        panic!("a decoder bug");
    }
    let mut app2 = new_drawing_app();
    let task2 = app2.read_embedded_image_with(png.clone(), panicking_embed);
    assert!(app2.script_busy());
    app2.drive_headless_task(task2).unwrap();
    assert!(!app2.script_busy());
    assert!(app2.tabs[0].active_cmd.is_none());
    let last2 = app2.command_line.history.last().unwrap().text.clone();
    assert!(
        last2.contains("IMAGEEMBED failed: a decoder bug"),
        "got: {last2}"
    );

    let _ = std::fs::remove_file(png);
}

#[test]
fn closed_or_replaced_drawing_drops_image_read_safely() {
    let png = write_png("closed", 4, 2);

    // Replaced drawing (document_generation bumped).
    let mut app = new_drawing_app();
    let task = app.read_image_for_attach(png.clone());
    let err_rev = app.command_line.error_revision;
    app.tabs[0].document_generation += 1;
    app.drive_headless_task(task).unwrap();
    assert!(!app.script_busy());
    assert!(app.tabs[0].active_cmd.is_none());
    assert_eq!(app.command_line.error_revision, err_rev);

    // Closed tab.
    let mut app2 = new_drawing_app();
    let _ = app2.update(Message::Tab(TabMsg::New));
    assert!(app2.tabs.len() >= 2);
    let target_tab = app2.active_tab;
    app2.tabs[target_tab].is_start = false;
    let task2 = app2.read_image_for_attach(png.clone());
    let err_rev2 = app2.command_line.error_revision;
    app2.tabs.remove(target_tab);
    app2.active_tab = 0;
    app2.drive_headless_task(task2).unwrap();
    assert!(!app2.script_busy());
    assert!(app2.tabs[0].active_cmd.is_none());
    assert_eq!(app2.command_line.error_revision, err_rev2);

    let _ = std::fs::remove_file(png);
}

/// Typed beside the cursor, a width is the image's width wherever the cursor
/// stands, and `300,50` is the other corner.
#[test]
fn a_width_typed_beside_the_cursor_is_the_width_of_the_image() {
    use crate::ui::command_line::CommandLineMsg;
    let png = write_png("typed_width", 400, 200);
    for (typed, width) in [("100", 100.0), ("300,50", 300.0)] {
        let mut app = new_drawing_app();
        app.prefs.dyn_input = true;
        let task = app.read_image_for_attach(png.clone());
        app.drive_headless_task(task).unwrap();
        let origin = glam::DVec3::new(10.0, 20.0, 0.0);
        let _ = app.feed_command(crate::command::StepInput::Point(origin));
        app.point_input.last_point = Some(origin);
        app.tabs[0].last_cursor_world = glam::DVec3::new(40.0, 50.0, 0.0);
        app.sync_dyn_fields();
        for c in typed.chars() {
            let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.to_string())));
            app.sync_dyn_fields();
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let image = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                document::EntityType::RasterImage(img) => Some(img.clone()),
                _ => None,
            })
            .expect("the image");
        assert!((image.width() - width).abs() < 1e-6, "{typed}: {}", image.width());
    }
    let _ = std::fs::remove_file(png);
}
