use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::messages::{LayerImportMsg, TabMsg};
use crate::ui::window::block_palette::{BlockPaletteMsg, Item, MenuAction};
use crate::ui::window::design_center::{DesignCenterMsg, Source};
use crate::ui::window::table_cell_dialog::TableCellDialogMsg;
use document::entities::{EntityType, Line};
use document::tables::{BlockRecord, Layer};
use document::types::{Color, Vector3};
use document::{Document, DxfVersion};
use std::path::PathBuf;

fn new_drawing_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ocs_worker_file_reads_{tag}_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_dxf(path: &std::path::Path, build: impl FnOnce(&mut Document)) {
    let mut doc = Document::new();
    build(&mut doc);
    let bytes = crate::io::save_to_bytes(&doc, "dxf", DxfVersion::AC1032).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn add_block(doc: &mut Document, name: &str, end_x: f64) {
    let handle = doc.allocate_handle();
    let mut br = BlockRecord::new(name.to_string());
    br.handle = handle;
    doc.block_records.add(br).unwrap();
    let mut line = Line::new();
    line.common.owner_handle = handle;
    line.end = Vector3::new(end_x, 0.0, 0.0);
    doc.add_entity(EntityType::Line(line)).unwrap();
}

fn minimal_pdf() -> Vec<u8> {
    let mut pdf = Vec::new();
    let objects = [
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] >>\nendobj\n",
    ];
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = vec![0usize];
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_start = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets[1..] {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[test]
fn design_center_loads_browsed_drawing_off_ui_thread_and_drops_stale_read() {
    let dir = temp_dir("dc");
    let first = dir.join("first.dxf");
    let second = dir.join("second.dxf");
    write_dxf(&first, |doc| {
        let mut layer = Layer::new("DC_FIRST");
        layer.color = Color::from_index(1);
        doc.layers.add(layer).unwrap();
    });
    write_dxf(&second, |doc| {
        let mut layer = Layer::new("DC_SECOND");
        layer.color = Color::from_index(2);
        doc.layers.add(layer).unwrap();
    });

    let mut app = new_drawing_app();
    app.open_design_center();
    let initial_sources = app.dialogs.design_center.as_ref().unwrap().sources.len();

    let first_task = app.update(Message::DesignCenter(DesignCenterMsg::Picked(Ok(first.clone()))));
    assert_eq!(
        app.dialogs.design_center.as_ref().unwrap().sources.len(),
        initial_sources,
        "Picked must not load synchronously on the UI thread"
    );
    let second_task = app.update(Message::DesignCenter(DesignCenterMsg::Picked(Ok(second))));
    app.drive_headless_task(first_task).unwrap();
    assert_eq!(
        app.dialogs.design_center.as_ref().unwrap().sources.len(),
        initial_sources,
        "stale first read must be dropped after a newer pick"
    );

    app.drive_headless_task(second_task).unwrap();
    let state = app.dialogs.design_center.as_ref().unwrap();
    assert_eq!(state.sources.len(), initial_sources + 1);
    assert!(matches!(state.sources.last().unwrap().1, Source::File(..)));
    assert!(state.items.iter().any(|name| name == "DC_SECOND"));
    assert!(!state.items.iter().any(|name| name == "DC_FIRST"));

    let missing_task = app.update(Message::DesignCenter(DesignCenterMsg::Picked(Ok(
        dir.join("missing.dxf"),
    ))));
    app.drive_headless_task(missing_task).unwrap();
    assert_eq!(
        app.dialogs.design_center.as_ref().unwrap().sources.len(),
        initial_sources + 1
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawing read from disk is listed once, with what the file holds now, and
/// goes off the list alone or with the others. The open drawings stay.
#[test]
fn design_center_reads_a_file_again_and_takes_files_off_the_list() {
    let dir = temp_dir("dc_list");
    let write = |name: &str, layer: &str| {
        let path = dir.join(name);
        write_dxf(&path, |doc| doc.layers.add(Layer::new(layer)).unwrap());
        path
    };
    let mut app = new_drawing_app();
    app.open_design_center();
    let open = app.dialogs.design_center.as_ref().unwrap().sources.len();
    let send = |app: &mut crate::app::OpenCADStudio, msg| {
        let task = app.update(Message::DesignCenter(msg));
        app.drive_headless_task(task).unwrap();
        let state = app.dialogs.design_center.as_ref().unwrap();
        (state.sources.len() - open, state.source, state.items.clone())
    };
    let has = |items: &[String], layer: &str| items.iter().any(|name| name == layer);

    let a = write("a.dxf", "DC_OLD");
    let b = write("b.dxf", "DC_B");
    send(&mut app, DesignCenterMsg::Picked(Ok(a.clone())));
    send(&mut app, DesignCenterMsg::Picked(Ok(b.clone())));
    write("a.dxf", "DC_NEW");
    let (files, shown, items) = send(&mut app, DesignCenterMsg::Picked(Ok(a.clone())));
    assert_eq!((files, shown), (2, open), "listed once, in its place");
    assert!(has(&items, "DC_NEW") && !has(&items, "DC_OLD"));

    // Another place in the list, below the open drawings. What is shown stays.
    use crate::ui::window::design_center::Move;
    let c = write("c.dxf", "DC_C");
    send(&mut app, DesignCenterMsg::Picked(Ok(c.clone())));
    for (path, to, order, shown) in [
        (&c, Move::Top, "cab", 0),
        (&c, Move::Up, "cab", 0),
        (&a, Move::Bottom, "cba", 0),
        (&c, Move::Down, "bca", 1),
        (&a, Move::Up, "bac", 2),
        (&a, Move::Top, "abc", 2),
        (&c, Move::Bottom, "abc", 2),
    ] {
        let (_, source, items) = send(&mut app, DesignCenterMsg::Move(path.clone(), to));
        let names = app.dialogs.design_center.as_ref().unwrap().sources[open..].iter();
        let listed: String = names.map(|(name, _)| &name[..1]).collect();
        assert_eq!((listed.as_str(), source - open), (order, shown), "{to:?}");
        assert!(has(&items, "DC_C"));
    }
    send(&mut app, DesignCenterMsg::Remove(c));

    // The drawing shown stays shown when one before it goes.
    send(&mut app, DesignCenterMsg::Source(open + 1));
    let (files, shown, items) = send(&mut app, DesignCenterMsg::Remove(a.clone()));
    assert_eq!((files, shown), (1, open));
    assert!(has(&items, "DC_B"));

    // When it goes itself, the active drawing is shown.
    let (files, shown, items) = send(&mut app, DesignCenterMsg::Remove(b.clone()));
    assert!(files == 0 && shown < open && !has(&items, "DC_B"));

    send(&mut app, DesignCenterMsg::Picked(Ok(a.clone())));
    send(&mut app, DesignCenterMsg::Picked(Ok(b)));
    let (files, shown, items) = send(&mut app, DesignCenterMsg::RemoveAll);
    assert!(files == 0 && shown < open && !has(&items, "DC_B"));
    assert!(a.exists(), "the file itself stays");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layer_import_loads_picked_drawing_off_ui_thread_and_cancels_on_close() {
    let dir = temp_dir("layer_import");
    let source = dir.join("layers.dxf");
    write_dxf(&source, |doc| {
        let mut layer = Layer::new("WORKER_IMPORTED_LAYER");
        layer.color = Color::from_index(3);
        doc.layers.add(layer).unwrap();
    });

    let mut app = new_drawing_app();
    let stale_task = app.update(Message::LayerImport(LayerImportMsg::Picked(source.clone())));
    assert!(
        app.layer_manager.layer_import.is_none(),
        "Picked must not parse synchronously on the UI thread"
    );
    let _ = app.update(Message::LayerImport(LayerImportMsg::Close));
    app.drive_headless_task(stale_task).unwrap();
    assert!(
        app.layer_manager.layer_import.is_none(),
        "Close must discard an in-flight read"
    );

    let task = app.update(Message::LayerImport(LayerImportMsg::Picked(source)));
    assert!(app.layer_manager.layer_import.is_none());
    app.drive_headless_task(task).unwrap();
    let state = app.layer_manager.layer_import.as_ref().expect("layer import opened");
    assert!(state
        .rows
        .iter()
        .any(|row| row.layer.name == "WORKER_IMPORTED_LAYER"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_palette_loads_library_drawing_external_insert_and_redefine_off_ui_thread() {
    let dir = temp_dir("bp");
    let lib_dir = dir.join("folder");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let drawing = dir.join("LibDrawing.dxf");
    write_dxf(&drawing, |doc| {
        add_block(doc, "LibAlpha", 10.0);
        let mut line = Line::new();
        line.end = Vector3::new(25.0, 0.0, 0.0);
        doc.add_entity(EntityType::Line(line)).unwrap();
    });

    let mut app = new_drawing_app();
    let i = app.active_tab;

    // Library drawing scan defers until task is driven, and drops stale reads on navigation.
    let stale_task = app.update(Message::BlockPalette(BlockPaletteMsg::LibraryPicked(Ok(
        drawing.clone(),
    ))));
    assert!(app.block_dialogs.block_palette.library_dir.is_none());
    let _ = app.update(Message::BlockPalette(BlockPaletteMsg::LibrarySelect(
        lib_dir.display().to_string(),
    )));
    app.drive_headless_task(stale_task).unwrap();
    assert_eq!(
        app.block_dialogs.block_palette.library_dir.as_ref(),
        Some(&lib_dir)
    );

    let lib_task = app.update(Message::BlockPalette(BlockPaletteMsg::LibraryPicked(Ok(
        drawing.clone(),
    ))));
    app.drive_headless_task(lib_task).unwrap();
    assert_eq!(
        app.block_dialogs.block_palette.library_dir.as_ref(),
        Some(&drawing)
    );
    assert!(app
        .block_dialogs
        .block_palette
        .library_entries
        .iter()
        .any(|e| e.block.as_deref() == Some("LibAlpha")));

    // External drawing insertion defers import & command start until task is driven.
    let insert_task = app.palette_insert(Item::File(drawing.clone()), None);
    assert!(app.tabs[i].scene.session.document.block_records.get("LibDrawing").is_none());
    assert!(app.tabs[i].active_cmd.is_none());
    app.drive_headless_task(insert_task).unwrap();
    let record = app.tabs[i]
        .scene
        .session
        .document
        .block_records
        .get("LibDrawing")
        .expect("LibDrawing block imported");
    assert_eq!(record.entity_handles.len(), 1);
    assert!(app.tabs[i].active_cmd.is_some());

    // Redefine reloads the updated file off the UI thread.
    write_dxf(&drawing, |doc| {
        for x in [10.0, 20.0] {
            let mut line = Line::new();
            line.end = Vector3::new(x, 0.0, 0.0);
            doc.add_entity(EntityType::Line(line)).unwrap();
        }
    });
    let redefine_task = app.update(Message::BlockPalette(BlockPaletteMsg::Menu(
        Item::File(drawing),
        MenuAction::Redefine,
    )));
    let br_handle = app.tabs[i]
        .scene
        .session
        .document
        .block_records
        .get("LibDrawing")
        .unwrap()
        .handle;
    assert_eq!(
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| e.common().owner_handle == br_handle)
            .count(),
        1
    );
    app.drive_headless_task(redefine_task).unwrap();
    assert_eq!(
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| e.common().owner_handle == br_handle)
            .count(),
        2
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_template_loads_off_ui_thread_and_ignores_switched_tab() {
    let dir = temp_dir("layout_tpl");
    let tpl = dir.join("tpl.dxf");
    write_dxf(&tpl, |doc| {
        let br = doc.allocate_handle();
        let mut record = BlockRecord::new("*Paper_Space9".to_string());
        record.handle = br;
        doc.block_records.add(record).unwrap();
        let layout_h = doc.allocate_handle();
        let mut layout = document::objects::Layout::new("PlanSheet");
        layout.block_record = br;
        layout.handle = layout_h;
        doc.objects
            .insert(layout_h, document::objects::ObjectType::Layout(Box::new(layout)));
    });

    let mut app = new_drawing_app();
    let tab0 = app.active_tab;
    let task = app.insert_template_layouts(&tpl.to_string_lossy(), "PlanSheet");
    assert!(
        !app.tabs[tab0]
            .scene
            .layout_names()
            .iter()
            .any(|n| n == "PlanSheet"),
        "template must not load synchronously on the UI thread"
    );
    app.drive_headless_task(task).unwrap();
    assert!(app.tabs[tab0]
        .scene
        .layout_names()
        .iter()
        .any(|n| n == "PlanSheet"));

    // Switching tabs before the worker finishes discards the stale load.
    let stale_task = app.insert_template_layouts(&tpl.to_string_lossy(), "PlanSheet");
    let _ = app.update(Message::Tab(TabMsg::New));
    let tab1 = app.active_tab;
    assert_ne!(tab0, tab1);
    app.drive_headless_task(stale_task).unwrap();
    assert!(!app.tabs[tab1]
        .scene
        .layout_names()
        .iter()
        .any(|n| n == "PlanSheet"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_cell_block_loads_external_drawing_off_ui_thread() {
    let dir = temp_dir("table_cell");
    let block_file = dir.join("CellSymbol.dxf");
    write_dxf(&block_file, |doc| {
        let mut line = Line::new();
        line.end = Vector3::new(12.0, 0.0, 0.0);
        doc.add_entity(EntityType::Line(line)).unwrap();
    });

    let mut app = new_drawing_app();
    let i = app.active_tab;
    let table = document::entities::Table::new(Vector3::ZERO, 1, 1);
    let handle = app.tabs[i].scene.add_entity(EntityType::Table(Box::new(table)));
    app.tabs[i].scene.session.selection_set.table_cells =
        Some(crate::scene::TableCellSelection {
            table: handle,
            anchor: (0, 0),
            end: (0, 0),
        });

    let state = crate::ui::window::table_cell_dialog::CellBlockState {
        names: Vec::new(),
        name: "CellSymbol".into(),
        path: block_file.to_string_lossy().into_owned(),
        alignment: 1,
        scale: "1".into(),
        autofit: true,
        rotation: "0".into(),
    };
    app.table_edit_ui.table_cell_block = Some(state);
    app.active_modal = Some(ModalKind::TableCellBlock);

    let task = app.update(Message::TableCellDialog(TableCellDialogMsg::Ok));
    assert!(
        app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("CellSymbol")
            .is_none(),
        "external cell block must not load synchronously on the UI thread"
    );
    app.drive_headless_task(task).unwrap();
    assert!(app.tabs[i]
        .scene
        .session
        .document
        .block_records
        .get("CellSymbol")
        .is_some());
    let Some(EntityType::Table(updated)) = app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("table missing");
    };
    assert!(updated
        .cell(0, 0)
        .unwrap()
        .contents
        .iter()
        .any(|c| c.block_handle.is_some()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdfimportfile_reads_pdf_off_ui_thread_and_errors_for_missing_file() {
    let dir = temp_dir("pdfimportfile");
    let missing = dir.join("missing.pdf");
    let valid = dir.join("sample.pdf");
    std::fs::write(&valid, minimal_pdf()).unwrap();

    let mut app = new_drawing_app();
    let _ = app.update(Message::Command(format!("_PDFIMPORTFILE {}", missing.display())));
    assert!(app.command_line.history_plain_text().contains("not found."));
    assert!(app.active_modal != Some(ModalKind::PdfImportFile));

    let path_str = valid.to_string_lossy().into_owned();
    let task = app.update(Message::Command(format!("_PDFIMPORTFILE {path_str}")));
    assert!(
        app.active_modal != Some(ModalKind::PdfImportFile),
        "_PDFIMPORTFILE must defer opening until the worker read completes"
    );
    app.drive_headless_task(task).unwrap();
    assert!(crate::scene::model::pdf_raster::registered_source_bytes(&path_str).is_some());
    assert_eq!(app.active_modal, Some(ModalKind::PdfImportFile));

    let _ = std::fs::remove_dir_all(&dir);
}
