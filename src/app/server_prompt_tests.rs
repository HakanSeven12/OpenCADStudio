//! A drawing uses the servers that it names only after the user allows them.

use super::*;
use crate::ui::window::server_prompt::ServerMsg;
use document::sheet_set as ss;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// A web server on this machine with one picture, and how often it was asked.
fn picture_server() -> (u16, Arc<AtomicUsize>) {
    use std::io::{Read, Write};
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let _ = stream.read(&mut [0; 2048]);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&png);
        }
    });
    (port, requests)
}

/// A drawing on disk with one image that is at `reference`.
fn drawing_with_image(folder: &std::path::Path, reference: &str) -> PathBuf {
    let mut doc = document::Document::new();
    let definition = doc.allocate_handle();
    let mut image_definition = document::objects::ImageDefinition::new(reference);
    image_definition.handle = definition;
    doc.objects.insert(
        definition,
        document::objects::ObjectType::ImageDefinition(image_definition),
    );
    let mut image =
        document::entities::RasterImage::new(reference, document::types::Vector3::ZERO, 4.0, 4.0);
    image.definition_handle = Some(definition);
    doc.add_entity(document::EntityType::RasterImage(Box::new(image)))
        .unwrap();
    let path = folder.join("host.dxf");
    crate::io::save(&doc, &path).unwrap();
    path
}

/// Opens `path` as a click on it does.
fn open(path: &std::path::Path) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    // The question needs a window.
    app.lifecycle.headless = false;
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(path.into())));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.tabs[app.active_tab].current_path.as_deref(), Some(path));
    app
}

fn answer(app: &mut OpenCADStudio, answer: ServerMsg) {
    let task = app.update(Message::Server(answer));
    app.drive_headless_task(task).unwrap();
}

fn asked(app: &OpenCADStudio) -> Vec<String> {
    let open = app.active_modal == Some(ModalKind::ServerPrompt);
    let asked = app.server_prompt.asked();
    assert_eq!(open, asked.is_some());
    asked.map_or_else(Vec::new, |(_, servers)| servers.to_vec())
}

fn images(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.models.images.len()
}

#[test]
fn an_image_on_a_web_server_loads_only_after_allow() {
    let folder = tempfile::tempdir().unwrap();
    let (port, requests) = picture_server();
    let path = drawing_with_image(folder.path(), &format!("http://127.0.0.1:{port}/a.png"));

    let mut app = open(&path);
    assert_eq!(asked(&app), ["127.0.0.1"]);
    assert_eq!(
        requests.load(Ordering::SeqCst),
        0,
        "opening contacts nobody"
    );
    answer(&mut app, ServerMsg::Refuse);
    assert!(asked(&app).is_empty());
    // Also after a later change of its references.
    app.check_servers(app.active_tab);
    let _ = app.update(Message::Noop);
    assert!(asked(&app).is_empty(), "a drawing asks once");
    assert_eq!((requests.load(Ordering::SeqCst), images(&app)), (0, 0));

    let mut app = open(&path);
    assert_eq!(asked(&app), ["127.0.0.1"], "opened again, it asks again");
    answer(&mut app, ServerMsg::Allow);
    assert!(requests.load(Ordering::SeqCst) > 0);
    assert_eq!(images(&app), 1);
    let tab = &app.tabs[app.active_tab];
    assert!(!tab.dirty, "loading the image is no edit");
    assert!(app.prefs.trusted_servers.is_empty());

    let app = open(&path);
    assert!(asked(&app).is_empty(), "allowed until the app closes");
    assert_eq!(images(&app), 1);
}

#[test]
fn always_allow_loads_the_image_too() {
    let folder = tempfile::tempdir().unwrap();
    let (port, requests) = picture_server();
    // Another name than in the other tests: an answer is for the whole process.
    let path = drawing_with_image(folder.path(), &format!("http://localhost:{port}/a.png"));
    let mut app = open(&path);
    assert_eq!(asked(&app), ["localhost"]);
    answer(&mut app, ServerMsg::AllowAlways);
    assert!(requests.load(Ordering::SeqCst) > 0);
    assert_eq!(images(&app), 1);
}

#[test]
fn always_allow_keeps_the_server_in_the_settings() {
    let folder = tempfile::tempdir().unwrap();
    let path = drawing_with_image(folder.path(), "https://always.invalid/a.png");
    let mut app = open(&path);
    assert_eq!(asked(&app), ["always.invalid"]);
    answer(&mut app, ServerMsg::AllowAlways);
    assert_eq!(app.prefs.trusted_servers, ["always.invalid"]);
    assert_eq!(app.current_settings().trusted_servers, ["always.invalid"]);
}

#[test]
fn closing_the_question_does_not_allow_the_server() {
    let folder = tempfile::tempdir().unwrap();
    let path = drawing_with_image(folder.path(), "https://closed.invalid/a.png");
    let mut app = open(&path);
    let _ = app.update(Message::CloseModal);
    assert!(asked(&app).is_empty());
    assert!(!crate::servers::allowed("https://closed.invalid/a.png"));
}

#[test]
fn a_run_without_a_window_reports_the_server_and_does_not_ask() {
    let folder = tempfile::tempdir().unwrap();
    let path = drawing_with_image(folder.path(), "https://silent.invalid/a.png");
    let mut app = OpenCADStudio::new_for_test();
    app.lifecycle.headless = true;
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)));
    app.drive_headless_task(task).unwrap();
    assert!(asked(&app).is_empty());
    assert!(app
        .command_line
        .history
        .iter()
        .any(|line| line.text.contains("silent.invalid")));
}

/// Each reader of a drawing's file, with a file that it can read. The file
/// names are not used elsewhere: some readers first look for bytes that a test
/// registered under the same name.
#[test]
fn no_reader_opens_a_network_path_before_the_server_is_allowed() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
        .save(at("on-a-server.png"))
        .unwrap();
    std::fs::write(at("on-a-server.csv"), "1,2\n").unwrap();
    std::fs::write(at("on-a-server.pdf"), "%PDF").unwrap();
    std::fs::write(
        at("on-a-server.shx"),
        "AutoCAD-86 shapes 1.0\r\n\x1a\0\0\0\0\0\0",
    )
    .unwrap();
    crate::io::save(&document::Document::new(), &at("on-a-server.dwg")).unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    let elsewhere = tempfile::tempdir().unwrap();
    let base = elsewhere.path();
    let path = |name: &str| share.path(name);
    type Reader<'a> = (&'a str, Box<dyn Fn() -> bool + 'a>);
    let readers: [Reader; 12] = [
        (
            "image path",
            Box::new(|| {
                crate::io::resolve_image_file(&path("on-a-server.png"), Some(base)).is_some()
            }),
        ),
        (
            "image pixels",
            Box::new(|| {
                crate::scene::model::image_model::decode_reference(&path("on-a-server.png"))
                    .is_some()
            }),
        ),
        (
            "xref",
            Box::new(|| crate::io::xref::resolve_path(&path("on-a-server.dwg"), base).is_some()),
        ),
        (
            "underlay",
            Box::new(|| {
                ocs_model::media::pdf_source::source_bytes(&path("on-a-server.pdf")).is_some()
            }),
        ),
        (
            "plot style",
            Box::new(|| {
                crate::io::plot_style::drawing_table_path(&path("on-a-server.pdf"), Some(base))
                    .is_some()
            }),
        ),
        (
            "shape file",
            Box::new(|| {
                crate::text::shape_files::find_shape_file(&path("on-a-server.shx"), Some(base))
                    .is_some()
            }),
        ),
        (
            "font on disk",
            Box::new(|| crate::text::shx::file_on_disk(&path("on-a-server.shx"))),
        ),
        (
            "font",
            Box::new(|| crate::text::shx::load_file(&path("on-a-server.shx")).is_some()),
        ),
        (
            "data link",
            Box::new(|| {
                annotation_data::read_tabular_file(
                    std::path::Path::new(&path("on-a-server.csv")),
                    None,
                    crate::ui::window::annotation_data::LinkRange::EntireSheet,
                    None,
                )
                .is_ok()
            }),
        ),
        (
            "background image",
            Box::new(|| crate::ui::window::pdf_dialogs::bg_image_exists(&path("on-a-server.png"))),
        ),
        (
            "extraction source",
            Box::new(|| {
                let source = path("on-a-server.dwg");
                annotation_data::collect_drawing_paths(source.as_ref(), false, &mut Vec::new())
                    .is_ok()
            }),
        ),
        (
            "plotted link",
            Box::new(|| {
                let url = path("on-a-server.dwg");
                // A link that was looked up has the file's real path.
                let link = crate::output::plot::PlotLink {
                    url: url.clone(),
                    ..Default::default()
                };
                // As text: `//tmp/a` and `/tmp/a` are equal as paths.
                link.drawing(None).unwrap().to_string_lossy() != url.as_str()
            }),
        ),
    ];
    for (name, reads) in &readers {
        assert!(!reads(), "{name} opened the file");
    }
    share.allow();
    // A font that was missing is looked for again.
    crate::io::font_repo::forget_font_paths();
    for (name, reads) in &readers {
        assert!(reads(), "{name} did not open the file");
    }
}

/// A drawing on disk whose external reference, one line, is on a share.
struct HostWithXref {
    share: crate::servers::for_tests::Share,
    path: PathBuf,
    _folders: [tempfile::TempDir; 2],
}

impl HostWithXref {
    fn new() -> Option<Self> {
        let folders = [(); 2].map(|_| tempfile::tempdir().unwrap());
        let mut plan = document::Document::new();
        let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
        plan.add_entity(document::EntityType::Line(line)).unwrap();
        crate::io::save(&plan, &folders[0].path().join("plan.dwg")).unwrap();
        let share = crate::servers::for_tests::Share::of(folders[0].path())?;
        let mut host = document::Document::new();
        let mut block = document::tables::BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = share.path("plan.dwg");
        block.handle = host.allocate_handle();
        host.block_records.add(block).unwrap();
        let path = folders[1].path().join("host.dwg");
        crate::io::save(&host, &path).unwrap();
        Some(Self {
            share,
            path,
            _folders: folders,
        })
    }
}

#[test]
fn an_xref_on_a_file_server_loads_after_allow() {
    let Some(host) = HostWithXref::new() else {
        return;
    };
    let mut app = open(&host.path);
    let status = |app: &OpenCADStudio| app.tabs[app.active_tab].xref_report[0].2.to_string();
    let lines = |app: &OpenCADStudio| {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        doc.entities()
            .filter(|entity| matches!(entity, document::EntityType::Line(_)))
            .count()
    };
    assert_eq!(asked(&app), [host.share.server()]);
    assert_ne!(status(&app), "loaded");
    assert_eq!(lines(&app), 0);
    answer(&mut app, ServerMsg::Allow);
    assert_eq!((status(&app).as_str(), lines(&app)), ("loaded", 1));
    assert!(!app.tabs[app.active_tab].dirty);
}

#[test]
fn a_drawing_opened_from_a_server_uses_that_server_without_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    drawing_with_image(folder.path(), &share.path("missing.png"));
    let app = open(std::path::Path::new(&share.path("host.dxf")));
    assert!(asked(&app).is_empty());
    assert!(crate::servers::allowed(&share.path("missing.png")));
}

#[test]
fn an_edited_drawing_gets_an_undo_step_for_the_loaded_references() {
    let Some(host) = HostWithXref::new() else {
        return;
    };
    let mut app = open(&host.path);
    answer(&mut app, ServerMsg::Refuse);
    let i = app.active_tab;
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 5,0"}"#);
    let steps = app.tabs[i].history.undo_stack.len();
    assert!(steps > 0 && app.tabs[i].dirty);
    // As after a change in the reference manager.
    app.tabs[i].servers_asked.clear();
    app.check_servers(i);
    let _ = app.update(Message::Noop);
    assert_eq!(asked(&app), [host.share.server()]);
    answer(&mut app, ServerMsg::Allow);
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps + 1);
    assert!(app.tabs[i].dirty);
}

#[test]
fn every_open_drawing_gets_its_references_after_one_allow() {
    let Some(host) = HostWithXref::new() else {
        return;
    };
    let second = host.path.with_file_name("second.dwg");
    std::fs::copy(&host.path, &second).unwrap();
    let mut app = open(&host.path);
    // The second one opens while the question of the first one waits.
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(second)));
    app.drive_headless_task(task).unwrap();
    let drawings: Vec<usize> = (0..app.tabs.len())
        .filter(|&i| !app.tabs[i].xref_report.is_empty())
        .collect();
    assert_eq!(drawings.len(), 2);
    assert_eq!(asked(&app), [host.share.server()]);
    answer(&mut app, ServerMsg::Allow);
    for i in drawings {
        assert_eq!(app.tabs[i].xref_report[0].2, "loaded");
        assert!(!app.tabs[i].dirty);
    }
    assert!(asked(&app).is_empty());
}

#[test]
fn a_server_allowed_during_an_open_counts_for_that_drawing() {
    let Some(host) = HostWithXref::new() else {
        return;
    };
    let mut app = open(&host.path);
    let second = host.path.with_file_name("second.dwg");
    std::fs::copy(&host.path, &second).unwrap();
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(second.clone())));
    assert!(app.file_jobs.opening.is_some());
    // Its xref is read as refused; then the answer comes.
    let progress = Arc::new(crate::io::OpenProgressState::new(
        crate::app::OPEN_PHASE_READING,
    ));
    let opened = iced::futures::executor::block_on(crate::loader::open_path_with_phase(
        second.clone(),
        progress,
        None,
    ));
    let (name, path, doc, caches, session) = *opened.unwrap();
    drop(task);
    let _ = app.update(Message::Server(ServerMsg::Allow));
    let task = app.on_file_opened(name, path, doc, caches, session);
    app.drive_headless_task(task).unwrap();
    let tab = &app.tabs[app.active_tab];
    assert_eq!(tab.current_path.as_ref(), Some(&second));
    assert_eq!(tab.xref_report[0].2, "loaded");
}

#[test]
fn a_window_that_covers_the_question_does_not_lose_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = drawing_with_image(folder.path(), "https://covered.invalid/a.png");
    let mut app = open(&path);
    app.active_modal = Some(ModalKind::ExtractionOutdated);
    let _ = app.update(Message::Noop);
    assert_eq!(app.active_modal, Some(ModalKind::ExtractionOutdated));
    app.close_active_modal();
    let _ = app.update(Message::Noop);
    assert_eq!(asked(&app), ["covered.invalid"]);
}

#[test]
fn the_question_goes_away_with_its_drawing() {
    let folder = tempfile::tempdir().unwrap();
    let path = drawing_with_image(folder.path(), "https://gone.invalid/a.png");
    let mut app = open(&path);
    let i = app.active_tab;
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    app.active_tab = 0;
    app.tabs.remove(i);
    app.active_tab = app.tabs.len() - 1;
    let _ = app.update(Message::Noop);
    assert!(asked(&app).is_empty());
    assert_eq!(app.active_modal, None);
}

#[test]
fn a_reload_asks_again_about_a_refused_server() {
    let Some(host) = HostWithXref::new() else {
        return;
    };
    let mut app = open(&host.path);
    answer(&mut app, ServerMsg::Refuse);
    let _ = app.update(Message::Command("XRELOAD".into()));
    assert_eq!(asked(&app), [host.share.server()]);
}

#[test]
fn a_sheet_set_on_a_server_opens_after_allow() {
    for set_is_local in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
            return;
        };
        let own = tempfile::tempdir().unwrap();
        // The drawing names the set, or the set names a folder of sheets.
        let mut set = ss::SheetSetDatabase::new("Plans", "");
        let file = if set_is_local {
            let folder = ss::prop("FileName", 8, &share.path("sheets"));
            let mut resource = ss::Element::new("AcSmFileReference");
            resource.children.push(folder);
            set.sheet_set_mut().children.push(resource);
            own.path().join("plans.dst")
        } else {
            folder.path().join("plans.dst")
        };
        std::fs::write(&file, set.to_bytes()).unwrap();
        let mut host = document::Document::new();
        host.set_sheet_set_data(&ss::SheetSetData {
            sheet_set_file_name: if set_is_local {
                file.to_string_lossy().into_owned()
            } else {
                share.path("plans.dst")
            },
            ..Default::default()
        });
        let path = own.path().join("host.dwg");
        crate::io::save(&host, &path).unwrap();
        let mut app = open(&path);
        assert_eq!(asked(&app), [share.server()], "{set_is_local}");
        assert!(app.sheet_sets.sheet_set.sets.is_empty(), "{set_is_local}");
        // Only the local set was looked for.
        assert_eq!(!app.sheet_sets.sheet_set.found.is_empty(), set_is_local);
        answer(&mut app, ServerMsg::Allow);
        assert_eq!(app.sheet_sets.sheet_set.sets.len(), 1, "{set_is_local}");
    }
}

#[test]
fn a_local_file_of_the_same_name_does_not_replace_the_path_on_a_server() {
    let folder = tempfile::tempdir().unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    let own = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("plan.pdf"), "on the server").unwrap();
    std::fs::write(own.path().join("plan.pdf"), "beside the drawing").unwrap();
    let stored = share.path("plan.pdf");
    let mut doc = document::Document::new();
    let mut definition = document::objects::UnderlayDefinition::pdf(&stored, "1");
    definition.handle = doc.allocate_handle();
    let handle = definition.handle;
    doc.objects.insert(
        handle,
        document::objects::ObjectType::UnderlayDefinition(definition),
    );
    let path = own.path().join("host.dwg");
    crate::io::save(&doc, &path).unwrap();
    let mut app = open(&path);
    let named = |app: &OpenCADStudio| {
        let doc = &app.tabs[app.active_tab].scene.session.document;
        match doc.objects.get(&handle) {
            Some(document::objects::ObjectType::UnderlayDefinition(d)) => d.file_path.clone(),
            _ => panic!("the underlay"),
        }
    };
    let shown = || ocs_model::media::pdf_source::source_bytes(&stored).map(|b| b.to_vec());
    assert_eq!(named(&app), stored);
    assert_eq!(shown().as_deref(), Some(&b"beside the drawing"[..]));
    answer(&mut app, ServerMsg::Allow);
    assert_eq!(named(&app), stored);
    assert_eq!(shown().as_deref(), Some(&b"on the server"[..]));
}

#[test]
fn the_options_window_adds_and_removes_servers() {
    use crate::ui::window::options::OptionsMsg;
    let mut app = OpenCADStudio::new_for_test();
    let send = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::Options(msg));
    };
    send(&mut app, OptionsMsg::Open);
    // Not a server yet: nothing is added and the text stays.
    send(&mut app, OptionsMsg::ServerInputChanged("options".into()));
    send(&mut app, OptionsMsg::AddServer);
    assert!(app.prefs.trusted_servers.is_empty());
    assert_eq!(app.options_dialog.server_input, "options");
    for _ in 0..2 {
        let typed = "https://Options.invalid/plans";
        send(&mut app, OptionsMsg::ServerInputChanged(typed.into()));
        send(&mut app, OptionsMsg::AddServer);
    }
    assert_eq!(app.prefs.trusted_servers, ["options.invalid"]);
    assert!(app.options_dialog.server_input.is_empty());
    // Removing a server also takes back an Allow of this session.
    crate::servers::allow(["options.invalid".to_string()]);
    send(&mut app, OptionsMsg::RemoveServer("options.invalid".into()));
    assert!(app.prefs.trusted_servers.is_empty());
    assert!(!crate::servers::allowed("https://options.invalid/a.png"));
}

#[test]
fn cancel_in_options_puts_the_servers_back() {
    use crate::ui::window::options::OptionsMsg;
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.trusted_servers = vec!["kept.invalid".into()];
    for msg in [
        OptionsMsg::Open,
        OptionsMsg::RemoveServer("kept.invalid".into()),
        OptionsMsg::ServerInputChanged("//other/share".into()),
        OptionsMsg::AddServer,
    ] {
        let _ = app.update(Message::Options(msg));
    }
    assert_eq!(app.prefs.trusted_servers, [r"\\other"]);
    assert!(app.options_dirty());
    let _ = app.update(Message::Options(OptionsMsg::Close));
    assert_eq!(app.prefs.trusted_servers, ["kept.invalid"]);
}

/// Checked in the settings only: the switch itself is for the whole process,
/// and other tests run beside this one.
#[test]
fn allow_all_servers_is_off_at_first_and_is_kept() {
    let settings = crate::app::settings::UserSettings::default();
    assert!(!settings.allow_all_servers);
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.allow_all_servers = true;
    assert!(app.current_settings().allow_all_servers);
}

/// A sheet set file in `folder` whose sheets are in a folder on `server_path`.
fn set_naming(folder: &std::path::Path, server_path: &str) -> PathBuf {
    let mut set = ss::SheetSetDatabase::new("Plans", "");
    let mut resource = ss::Element::new("AcSmFileReference");
    resource.children.push(ss::prop("FileName", 8, server_path));
    set.sheet_set_mut().children.push(resource);
    let file = folder.join("plans.dst");
    std::fs::write(&file, set.to_bytes()).unwrap();
    file
}

fn open_set(app: &mut OpenCADStudio, file: &std::path::Path) {
    use crate::ui::window::sheet_set::SheetSetMsg;
    let task = app.update(Message::SheetSet(SheetSetMsg::OpenPicked(Some(
        file.into(),
    ))));
    app.drive_headless_task(task).unwrap();
}

#[test]
fn a_sheet_set_that_the_user_opens_asks_for_the_servers_it_names() {
    let folder = tempfile::tempdir().unwrap();
    let file = set_naming(folder.path(), "https://sheets.invalid/plans");
    let mut app = OpenCADStudio::new_for_test();
    open_set(&mut app, &file);
    assert_eq!(asked(&app), ["sheets.invalid"]);
    assert!(app.sheet_sets.sheet_set.sets.is_empty());
    answer(&mut app, ServerMsg::Refuse);
    assert!(app.sheet_sets.sheet_set.sets.is_empty(), "it stays closed");
    assert!(app
        .command_line
        .history
        .iter()
        .any(|line| line.text.contains("sheets.invalid")));
    // The user opens it again: that is a new question.
    open_set(&mut app, &file);
    assert_eq!(asked(&app), ["sheets.invalid"]);
    answer(&mut app, ServerMsg::Allow);
    assert_eq!(app.sheet_sets.sheet_set.sets.len(), 1);
    assert_eq!(app.sheet_sets.sheet_set.current, Some(0));
    assert!(asked(&app).is_empty());
}

/// Another person can change the file of a set that is open. The set stays in
/// its place as it was: a dialog can hold its index.
#[test]
fn an_open_sheet_set_that_gets_a_new_server_asks_too() {
    use crate::ui::window::sheet_set::SheetSetMsg;
    let (folder, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = set_naming(folder.path(), "sheets");
    let shown = set_naming(other.path(), "sheets");
    let mut app = OpenCADStudio::new_for_test();
    open_set(&mut app, &file);
    open_set(&mut app, &shown);
    let _ = app.update(Message::SheetSet(SheetSetMsg::Poll));
    assert!(asked(&app).is_empty(), "local sheets need no question");
    let names_server = |app: &OpenCADStudio| {
        let set = &app.sheet_sets.sheet_set.sets[0];
        assert_eq!(set.path.as_deref(), file.to_str());
        format!("{:?}", set.root).contains("changed.invalid")
    };
    set_naming(folder.path(), "https://changed.invalid/plans");
    let _ = app.update(Message::SheetSet(SheetSetMsg::Poll));
    assert_eq!(asked(&app), ["changed.invalid"]);
    assert_eq!(app.sheet_sets.sheet_set.sets.len(), 2);
    assert!(!names_server(&app), "the change is not used before Allow");
    answer(&mut app, ServerMsg::Refuse);
    let _ = app.update(Message::SheetSet(SheetSetMsg::Poll));
    assert!(asked(&app).is_empty(), "one change asks once");
    let _ = app.update(Message::SheetSet(SheetSetMsg::PickSet(Some(0))));
    let _ = app.update(Message::SheetSet(SheetSetMsg::Refresh));
    assert_eq!(asked(&app), ["changed.invalid"]);
    assert!(!names_server(&app));
    answer(&mut app, ServerMsg::Allow);
    assert_eq!(app.sheet_sets.sheet_set.sets.len(), 2);
    assert!(names_server(&app));
}

/// A script learns at once that the set did not open.
#[test]
fn a_sheet_set_does_not_wait_when_nobody_can_answer() {
    let folder = tempfile::tempdir().unwrap();
    let file = set_naming(folder.path(), "https://script-set.invalid/plans");
    let mut app = OpenCADStudio::new_for_test();
    app.lifecycle.headless = true;
    let error = app.open_sheet_set(&file, true).unwrap_err();
    assert!(error.contains("script-set.invalid"), "{error}");
    assert!(app.sheet_sets.sheet_set.sets.is_empty());
}

#[test]
fn a_sheet_set_opened_by_a_typed_path_uses_that_server_without_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    set_naming(folder.path(), &share.path("sheets"));
    let mut app = OpenCADStudio::new_for_test();
    open_set(&mut app, std::path::Path::new(&share.path("plans.dst")));
    assert!(asked(&app).is_empty());
    assert_eq!(app.sheet_sets.sheet_set.sets.len(), 1);
}

/// Nobody sees a question that opens while a graph runs: the Escape that ends
/// the command of a node would answer it.
#[test]
fn no_question_opens_while_a_node_graph_runs() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let file = set_naming(folder.path(), "https://graph-runs.invalid/plans");
    app.check_servers_of(crate::app::server_prompt::Subject::SheetSet(file));
    app.graph_undo_open = true;
    let _ = app.update(Message::Noop);
    assert!(asked(&app).is_empty());
    app.graph_undo_open = false;
    let _ = app.update(Message::Noop);
    assert_eq!(asked(&app), ["graph-runs.invalid"]);
}

/// A folder that the user types is the user's own choice, here and in the
/// tests below.
#[test]
fn a_folder_that_the_user_types_for_a_sheet_set_needs_no_question() {
    use crate::ui::window::sheet_set::{MenuAction, RowKey, SheetSetMsg, SsDialog};
    let folder = tempfile::tempdir().unwrap();
    let file = set_naming(folder.path(), "sheets");
    let mut app = OpenCADStudio::new_for_test();
    open_set(&mut app, &file);
    let id = app.sheet_set_target("set").unwrap();
    let properties = || Message::SheetSet(SheetSetMsg::Menu(id.clone(), MenuAction::Properties));
    let _ = app.update(properties());
    let Some(SsDialog::Properties(p)) = &mut app.sheet_sets.sheet_set.dialog else {
        panic!("the properties are open");
    };
    let row = p
        .rows
        .iter_mut()
        .find(|row| row.key == RowKey::Folder("NewSheetLocation"))
        .expect("the folder of new sheets");
    row.value = "https://typed.invalid/sheets".into();
    let _ = app.update(Message::SheetSet(SheetSetMsg::Ok));
    let _ = app.update(Message::SheetSet(SheetSetMsg::Refresh));
    assert!(asked(&app).is_empty());
    // A folder that the user did not change allows nothing again.
    crate::servers::forget("typed.invalid");
    let _ = app.update(properties());
    let _ = app.update(Message::SheetSet(SheetSetMsg::Ok));
    let _ = app.update(Message::SheetSet(SheetSetMsg::Refresh));
    assert_eq!(asked(&app), ["typed.invalid"]);
}

#[test]
fn a_typed_folder_for_a_new_subset_needs_no_question() {
    use crate::ui::window::sheet_set::{MenuAction, SheetSetMsg, SsDialog};
    let folder = tempfile::tempdir().unwrap();
    let file = set_naming(folder.path(), "sheets");
    let mut app = OpenCADStudio::new_for_test();
    open_set(&mut app, &file);
    let id = app.sheet_set_target("set").unwrap();
    let new_subset = |id| Message::SheetSet(SheetSetMsg::Menu(id, MenuAction::NewSubset));
    let _ = app.update(new_subset(id));
    let Some(SsDialog::Form(form)) = &mut app.sheet_sets.sheet_set.dialog else {
        panic!("the form is open");
    };
    form.title = "Details".into();
    form.folder = "https://subset.invalid/sheets".into();
    let _ = app.update(Message::SheetSet(SheetSetMsg::Ok));
    let _ = app.update(Message::SheetSet(SheetSetMsg::Refresh));
    assert!(asked(&app).is_empty());
    // The folder that the form starts with allows nothing again.
    crate::servers::forget("subset.invalid");
    let _ = app.update(new_subset(app.sheet_set_target("Details").unwrap()));
    let Some(SsDialog::Form(form)) = &mut app.sheet_sets.sheet_set.dialog else {
        panic!("the form is open");
    };
    // Windows keeps the folder with backslashes.
    let server = crate::servers::server_of(&form.folder);
    assert_eq!(server.as_deref(), Some("subset.invalid"), "{}", form.folder);
    form.title = "More".into();
    let _ = app.update(Message::SheetSet(SheetSetMsg::Ok));
    let _ = app.update(Message::SheetSet(SheetSetMsg::Refresh));
    assert_eq!(asked(&app), ["subset.invalid"]);
}

#[test]
fn a_new_sheet_set_in_a_typed_folder_needs_no_question() {
    use crate::ui::window::sheet_set::{SheetSetMsg, SsDialog};
    let folder = tempfile::tempdir().unwrap();
    let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
        return;
    };
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.dispatch_command("NEWSHEETSET");
    let Some(SsDialog::Wizard(wizard)) = &mut app.sheet_sets.sheet_set.dialog else {
        panic!("the wizard is open");
    };
    wizard.folder = share.path("");
    wizard.name = "Plans".into();
    let _ = app.update(Message::SheetSet(SheetSetMsg::Ok));
    assert!(folder.path().join("Plans.dst").is_file());
    assert!(asked(&app).is_empty());
    assert_eq!(app.sheet_sets.sheet_set.sets.len(), 1, "it is open");
}
